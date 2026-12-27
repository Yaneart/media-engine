use crate::{
    Error, ExternalIds, MediaType,
    Namespace::{self, *},
};
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    future::Future,
};
mod adapters;
pub use adapters::*;

pub fn normalize_id(key: Namespace, raw: &Value) -> Option<String> {
    let number;
    let s = if let Some(s) = raw.as_str() {
        s.trim()
    } else {
        let n = raw.as_f64()?;
        if n.fract() != 0. || !(1.0..=9007199254740991.).contains(&n) {
            return None;
        }
        number = (n as u64).to_string();
        &number
    };
    if s.is_empty() || s.len() > 128 || !s.is_ascii() {
        return None;
    }
    let digits = |v: &str| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit());
    match key {
        Imdb => {
            ((9..=14).contains(&s.len()) && s[..2].eq_ignore_ascii_case("tt") && digits(&s[2..]))
                .then(|| s.to_ascii_lowercase())
        }
        Wikidata => {
            (s[..1].eq_ignore_ascii_case("q") && !s[1..].starts_with('0') && digits(&s[1..]))
                .then(|| s.to_ascii_uppercase())
        }
        _ => {
            let v = s.trim_start_matches('0');
            digits(v).then(|| v.into())
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Anchor {
    pub namespace: Namespace,
    pub value: String,
}
#[derive(Debug, Clone, Serialize)]
pub struct Evidence {
    #[serde(flatten)]
    pub id: Anchor,
    pub source: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub matched: Option<Anchor>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "code", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Diagnostic {
    InvalidId {
        namespace: String,
        source: &'static str,
    },
    UnsupportedNamespace {
        namespace: String,
        source: &'static str,
    },
    ExternalIdConflict {
        namespace: Namespace,
        source: &'static str,
    },
    AmbiguousId {
        namespace: Namespace,
    },
    SourceError {
        source: &'static str,
    },
    SourceTimeout {
        source: &'static str,
    },
    BudgetExhausted,
}
#[derive(Debug, Clone, Serialize)]
pub struct Resolution {
    pub r#type: MediaType,
    pub ids: ExternalIds,
    pub provenance: Vec<Evidence>,
    pub diagnostics: Vec<Diagnostic>,
}
impl Resolution {
    pub fn confirmed(&self, key: Namespace) -> bool {
        self.provenance
            .iter()
            .any(|e| e.id.namespace == key && e.matched.is_some())
    }
}
/// Infer an omitted query type only from one independently confirmed candidate.
pub fn unique_identity(candidates: &[Resolution]) -> Option<&Resolution> {
    let mut confirmed = candidates
        .iter()
        .filter(|r| r.provenance.iter().any(|e| e.matched.is_some()));
    let first = confirmed.next()?;
    confirmed.next().is_none().then_some(first)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentityRequest {
    pub source: &'static str,
    pub url: String,
    /// POST JSON when present, GET otherwise. Accept JSON for both.
    pub body: Option<Value>,
    pub user_agent: Option<&'static str>,
    pub max_bytes: usize,
}

struct Claim {
    source: &'static str,
    matched: Anchor,
    ids: ExternalIds,
}

// Rebuild from the original IDs so later disagreement can revoke an inferred ID.
// Replay in discovery order to discard descendants of a revoked anchor.
fn combine(
    initial: &ExternalIds,
    claims: &[Claim],
    diagnostics: &mut Vec<Diagnostic>,
) -> (ExternalIds, Vec<Evidence>) {
    let mut blocked: BTreeSet<_> = diagnostics
        .iter()
        .filter_map(|d| match d {
            Diagnostic::AmbiguousId { namespace } => Some(*namespace),
            _ => None,
        })
        .collect();
    loop {
        let mut ids = initial.clone();
        let mut evidence: Vec<_> = initial
            .iter()
            .map(|(&namespace, value)| Evidence {
                id: Anchor {
                    namespace,
                    value: value.clone(),
                },
                source: "initial",
                matched: None,
            })
            .collect();
        let mut order = vec![];
        let mut pending = BTreeMap::<Namespace, Vec<Evidence>>::new();
        for claim in claims {
            if ids.get(&claim.matched.namespace) != Some(&claim.matched.value) {
                continue;
            }
            for (&namespace, value) in &claim.ids {
                if blocked.contains(&namespace) {
                    continue;
                }
                let item = Evidence {
                    id: Anchor {
                        namespace,
                        value: value.clone(),
                    },
                    source: claim.source,
                    matched: Some(claim.matched.clone()),
                };
                if initial.contains_key(&namespace) {
                    evidence.push(item);
                    continue;
                }
                ids.entry(namespace).or_insert_with(|| {
                    order.push(namespace);
                    value.clone()
                });
                pending.entry(namespace).or_default().push(item);
            }
        }
        let mut changed = false;
        for namespace in order {
            let items = pending.remove(&namespace).unwrap();
            if items.iter().any(|e| e.id.value != ids[&namespace]) {
                blocked.insert(namespace);
                diagnostics.push(Diagnostic::AmbiguousId { namespace });
                changed = true;
            } else {
                evidence.extend(items)
            }
        }
        if !changed {
            return (ids, evidence);
        }
    }
}

/// Host transport enforces response limits while reading and maps non-2xx to errors.
/// A failed source does not invalidate other evidence. Cancellation stops the lookup.
pub async fn resolve_identity<F: Future<Output = Result<Vec<u8>, Error>>>(
    kind: MediaType,
    input: &Value,
    sources: &[IdentitySource],
    fetch: impl FnMut(IdentityRequest) -> F,
) -> Result<Resolution, Error> {
    resolve(kind, input, sources, fetch, None).await
}

pub(crate) async fn resolve<F: Future<Output = Result<Vec<u8>, Error>>>(
    kind: MediaType,
    input: &Value,
    sources: &[IdentitySource],
    mut fetch: impl FnMut(IdentityRequest) -> F,
    engine: Option<&crate::Engine>,
) -> Result<Resolution, Error> {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(10);
    let mut diagnostics = vec![];
    let mut initial = ExternalIds::new();
    for (name, raw) in input.as_object().ok_or(Error::InvalidQuery)? {
        if raw.is_null() {
            continue;
        }
        let Ok(key) = serde_json::from_value(Value::String(name.clone())) else {
            diagnostics.push(Diagnostic::UnsupportedNamespace {
                namespace: name.clone(),
                source: "initial",
            });
            continue;
        };
        if let Some(id) = normalize_id(key, raw) {
            initial.insert(key, id);
        } else {
            diagnostics.push(Diagnostic::InvalidId {
                namespace: name.clone(),
                source: "initial",
            });
        }
    }
    let mut claims = vec![];
    let mut completed = vec![];
    let mut calls = 0;
    let mut cache = vec![];
    let (mut ids, mut provenance) = combine(&initial, &claims, &mut diagnostics);
    for pass in 0..3 {
        let mut batch = vec![];
        for &adapter in sources {
            let Some(matched) = adapter.anchor(kind, &ids) else {
                continue;
            };
            if completed.contains(&(adapter, matched.clone())) {
                continue;
            }
            if calls == 12 || engine.is_some() && tokio::time::Instant::now() >= deadline {
                diagnostics.push(Diagnostic::BudgetExhausted);
                break;
            }
            calls += 1;
            batch.push((adapter, matched));
        }
        let mut responses = if let Some(engine) = engine {
            futures_util::future::try_join_all(batch.iter().map(|(adapter, matched)| async move {
                crate::runtime::outcome(
                    engine
                        .claims(*adapter, kind, matched.clone(), deadline)
                        .await,
                )
            }))
            .await?
        } else {
            vec![]
        }
        .into_iter();
        for (adapter, matched) in batch {
            let source = adapter.name();
            let result = match responses.next() {
                Some(result) => result,
                None => adapter.lookup(kind, &matched, &mut cache, &mut fetch).await,
            };
            let found = match result {
                Ok(found) => found,
                Err(Error::Cancelled) => return Err(Error::Cancelled),
                Err(Error::Providers(errors))
                    if errors
                        .iter()
                        .any(|f| f.code == crate::FailureCode::ProviderTimeout) =>
                {
                    diagnostics.push(Diagnostic::SourceTimeout { source });
                    continue;
                }
                Err(_) => {
                    diagnostics.push(Diagnostic::SourceError { source });
                    continue;
                }
            };
            completed.push((adapter, matched.clone()));
            if found.get(&matched.namespace) != Some(&matched.value) {
                continue;
            }
            let mut conflict = false;
            for (&namespace, v) in &found {
                if initial.get(&namespace).is_some_and(|id| id != v) {
                    diagnostics.push(Diagnostic::ExternalIdConflict { namespace, source });
                    conflict = true;
                }
            }
            if !conflict {
                claims.push(Claim {
                    source,
                    matched,
                    ids: found,
                })
            }
        }
        let previous = ids;
        (ids, provenance) = combine(&initial, &claims, &mut diagnostics);
        if ids == previous {
            break;
        }
        if pass == 2 {
            diagnostics.push(Diagnostic::BudgetExhausted)
        }
    }
    Ok(Resolution {
        r#type: kind,
        ids,
        provenance,
        diagnostics,
    })
}
