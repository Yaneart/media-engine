//! One engine per immutable host configuration and credential set.
mod cache;
mod limits;
use crate::*;
pub(crate) use cache::Cache;
use futures_util::future::BoxFuture;
use limits::Limits;
pub(crate) use limits::{Budget, deadline};
use serde_json::{Value, json};
use std::{
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::time::Instant;

const FRESH: Duration = Duration::from_secs(300);
const STALE: Duration = Duration::from_secs(1800);
const SHORT: Duration = Duration::from_secs(15);

#[derive(Default)]
pub struct EngineConfig {
    pub streaming: StreamingConfig,
    pub tmdb_configured: bool,
    pub shikimori_configured: bool,
    pub fresh_details: bool,
}

pub(crate) type Fetch<Q, T> = dyn Fn(Q) -> BoxFuture<'static, Result<T, Error>> + Send + Sync;
struct Inner {
    config: EngineConfig,
    fetch: Box<Fetch<IdentityRequest, Vec<u8>>>,
    stream: Box<Fetch<StreamRequest, Value>>,
    video: Cache<256>,
    cache: Cache,
    limits: Limits,
    clock: Box<dyn Fn() -> i64 + Send + Sync>,
}

#[derive(Clone)]
pub struct Engine(Arc<Inner>);

// Only adapters using the SDK default fetchJson retry get a second HTTP attempt.
// Primary metadata providers retry at the operation layer instead.
fn transport<
    Q: Clone + Send + 'static,
    T: Send + 'static,
    F: Future<Output = Result<T, Error>> + Send + 'static,
>(
    fetch: impl Fn(Q) -> F + Send + Sync + 'static,
    retry: fn(&Q) -> bool,
) -> Box<Fetch<Q, T>> {
    let fetch = Arc::new(fetch);
    Box::new(move |q| {
        let fetch = fetch.clone();
        Box::pin(async move {
            if !retry(&q) {
                return fetch(q).await;
            }
            let first = fetch(q.clone()).await;
            if matches!(&first,Err(Error::Providers(e)) if e.iter().any(|f|f.retryable)) {
                tokio::time::sleep(Duration::from_millis(150)).await;
                fetch(q).await
            } else {
                first
            }
        })
    })
}
fn identity_failed(identities: &[Resolution]) -> bool {
    identities.iter().any(|r| {
        r.diagnostics.iter().any(|d| {
            matches!(
                d,
                Diagnostic::SourceError { .. }
                    | Diagnostic::SourceTimeout { .. }
                    | Diagnostic::BudgetExhausted
            )
        })
    })
}

// Let ordinary failures participate in merging, but stop the entire batch on cancellation.
pub(crate) fn outcome<T>(result: Result<T, Error>) -> Result<Result<T, Error>, Error> {
    match result {
        Err(Error::Cancelled) => Err(Error::Cancelled),
        other => Ok(other),
    }
}

impl Engine {
    pub fn new<M, S>(
        config: EngineConfig,
        fetch: impl Fn(IdentityRequest) -> M + Send + Sync + 'static,
        stream: impl Fn(StreamRequest) -> S + Send + Sync + 'static,
    ) -> Self
    where
        M: Future<Output = Result<Vec<u8>, Error>> + Send + 'static,
        S: Future<Output = Result<Value, Error>> + Send + 'static,
    {
        Self::with_clock(config, fetch, stream, || {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as i64
        })
    }
    pub fn with_clock<M, S>(
        config: EngineConfig,
        fetch: impl Fn(IdentityRequest) -> M + Send + Sync + 'static,
        stream: impl Fn(StreamRequest) -> S + Send + Sync + 'static,
        clock: impl Fn() -> i64 + Send + Sync + 'static,
    ) -> Self
    where
        M: Future<Output = Result<Vec<u8>, Error>> + Send + 'static,
        S: Future<Output = Result<Value, Error>> + Send + 'static,
    {
        Self(Arc::new(Inner {
            config,
            fetch: transport(fetch, |q| {
                matches!(
                    q.source,
                    "shikimori" | "anilist" | "cinemeta" | "tmdb" | "tvmaze" | "wikidata"
                )
            }),
            stream: transport(stream, |q| {
                matches!(q.provider, "aniliberty-streaming" | "filmix-streaming")
            }),
            video: Cache::default(),
            cache: Cache::default(),
            limits: Limits::default(),
            clock: Box::new(clock),
        }))
    }
    pub async fn resolve_identity(
        &self,
        kind: MediaType,
        input: &Value,
    ) -> Result<Resolution, Error> {
        crate::identity::resolve(kind, input, &IDENTITY_SOURCES, &*self.0.fetch, Some(self)).await
    }
    pub(crate) async fn claims(
        &self,
        adapter: IdentitySource,
        kind: MediaType,
        anchor: Anchor,
        end: Instant,
    ) -> Result<ExternalIds, Error> {
        let key = format!("id:{adapter:?}:{kind:?}:{anchor:?}");
        let engine = self.clone();
        let name = adapter.name();
        let cache = &self.0.cache;
        if let Some((ids, _)) = cache.read(&key) {
            return Ok(ids);
        }
        let pending = cache
            .load(key.clone(), async move {
                let ids = tokio::time::timeout_at(
                    deadline(name),
                    adapter.lookup(kind, &anchor, &mut vec![], &mut &*engine.0.fetch),
                )
                .await
                .map_err(|_| limits::timeout(name))??;
                let ttl = if ids.get(&anchor.namespace) == Some(&anchor.value) {
                    Duration::from_secs(3600)
                } else {
                    FRESH
                };
                engine.0.cache.write(key, ids.clone(), ttl, Duration::ZERO);
                Ok(ids)
            })
            .1;
        tokio::time::timeout_at(end, pending)
            .await
            .map_err(|_| limits::timeout(name))?
    }
    pub(crate) fn client(&self) -> MetadataClient<&Fetch<IdentityRequest, Vec<u8>>> {
        let mut c = MetadataClient::new(&*self.0.fetch);
        c.tmdb_configured = self.0.config.tmdb_configured;
        c.shikimori_configured = self.0.config.shikimori_configured;
        c.engine = Some(self.clone());
        c
    }

    pub(crate) fn video(&self) -> &Cache<256> {
        &self.0.video
    }
    pub(crate) fn limits(&self) -> Limits {
        self.0.limits.clone()
    }

    async fn metadata<T: Clone + Send + Sync + 'static>(
        &self,
        key: String,
        routed: bool,
        work: impl Future<Output = Result<MetadataResponse<T>, Error>> + Send + 'static,
        policy: impl FnOnce(&MetadataResponse<T>) -> Option<(Duration, Duration)> + Send + 'static,
    ) -> Result<MetadataResponse<T>, Error> {
        let cache = &self.0.cache;
        let stale = match cache.read::<MetadataResponse<T>>(&key) {
            Some((mut hit, stale)) => {
                hit.cached = true;
                if !stale {
                    return Ok(hit);
                }
                hit.stale = true;
                Some(hit)
            }
            None => None,
        };
        let store = cache.clone();
        let (leader, pending) = cache.load(key.clone(), async move {
            if let Some((hit, false)) = store.read(&key) {
                return Ok(hit);
            }
            let value = work.await?;
            if !identity_failed(&value.identities)
                && let Some((ttl, window)) = policy(&value)
            {
                store.write(key, value.clone(), ttl, window);
            }
            Ok(value)
        });
        let Some(mut old) = stale else {
            return pending.await;
        };
        if routed {
            if leader {
                tokio::spawn(pending);
            }
            old.warnings.push(json!({"code":"STALE_CACHE_FALLBACK"}));
            return Ok(old);
        }
        match pending.await {
            Err(Error::Providers(failed))
                if !failed.is_empty() && failed.iter().all(|f| f.retryable) =>
            {
                old.providers = Providers {
                    requested: failed.iter().map(|e| e.provider.clone()).collect(),
                    successful: vec![],
                    failed,
                };
                old.counts.clear();
                old.warnings = vec![json!({"code":"STALE_CACHE_FALLBACK"})];
                Ok(old)
            }
            other => other,
        }
    }
    pub async fn related(&self, q: RelatedQuery) -> Result<MetadataResponse<Vec<Relation>>, Error> {
        let engine = self.clone();
        self.metadata(
            format!("related:{q:?}"),
            false,
            async move { engine.client().related(q).await },
            |v| (!v.providers.failed.iter().any(|e| e.retryable)).then_some((FRESH, STALE)),
        )
        .await
    }
    pub async fn search(
        &self,
        mut q: SearchQuery,
    ) -> Result<MetadataResponse<Vec<Metadata>>, Error> {
        q.validate()?;
        let engine = self.clone();
        self.metadata(
            format!("search:{q:?}"),
            true,
            async move { engine.client().search(q).await },
            |v| {
                if v.data.is_empty() {
                    return v
                        .providers
                        .failed
                        .is_empty()
                        .then_some((SHORT, Duration::ZERO));
                }
                (!v.providers.failed.iter().any(|e| e.retryable)).then_some((FRESH, STALE))
            },
        )
        .await
    }
    pub async fn details(
        &self,
        q: DetailsQuery,
    ) -> Result<MetadataResponse<Option<Metadata>>, Error> {
        let engine = self.clone();
        let fresh = self.0.config.fresh_details;
        let (q, mut identities) = self.client().prepare_details(q).await?;
        let routed = q.primary(&METADATA_PROVIDERS);
        let mut response = if identity_failed(&identities) {
            self.client().resolved_details(q).await?
        } else {
            self.metadata(
                format!("details:{q:?}"),
                routed,
                async move { engine.client().resolved_details(q).await },
                move |v| {
                    let m = v.data.as_ref()?;
                    let refresh = !v.providers.failed.is_empty()
                        || !v.warnings.is_empty()
                        || m.item.r#type != MediaType::Anime && m.fields.backdrop.is_none();
                    if fresh && refresh {
                        return None;
                    }
                    Some((
                        if refresh { SHORT } else { FRESH },
                        if fresh { Duration::ZERO } else { STALE },
                    ))
                },
            )
            .await?
        };
        identities.append(&mut response.identities);
        response.identities = identities;
        Ok(response)
    }
    fn player<'a>(
        &'a self,
        agent: &'a str,
        titles: Option<&'a [String]>,
    ) -> Playback<'a, &'a Fetch<StreamRequest, Value>, &'a (dyn Fn() -> i64 + Send + Sync)> {
        Playback {
            config: &self.0.config.streaming,
            fetch: &*self.0.stream,
            clock: &*self.0.clock,
            user_agent: agent,
            anime_titles: titles,
        }
    }
    fn cached_video(&self, key: &str) -> Option<Value> {
        let (mut v, _) = self.0.cache.read::<Value>(key)?;
        if video_ttl(&v, (self.0.clock)()).is_zero() {
            return None;
        }
        v["meta"]["cached"] = json!(true);
        v["meta"]["tookMs"] = json!(0);
        Some(v)
    }
    fn store_video(&self, key: String, v: &Value) {
        if v["state"]["status"] != "degraded" {
            self.0.cache.write(
                key,
                v.clone(),
                video_ttl(v, (self.0.clock)()),
                Duration::ZERO,
            )
        }
    }
    pub async fn availability(
        &self,
        mut q: StreamQuery,
        agent: &str,
        titles: Option<&[String]>,
    ) -> Result<Value, Error> {
        let key = video_key(&mut q, agent, titles)?;
        if let Some(v) = self.cached_video(&key) {
            return Ok(v);
        }
        let engine = self.clone();
        let agent = agent.to_owned();
        let titles = titles.map(<[_]>::to_vec);
        self.0
            .cache
            .load(key.clone(), async move {
                if let Some(v) = engine.cached_video(&key) {
                    return Ok(v);
                }
                let v = engine
                    .player(&agent, titles.as_deref())
                    .availability(q, &mut engine.client())
                    .await?;
                engine.store_video(key, &v);
                Ok(v)
            })
            .1
            .await
    }
    pub async fn progressively(
        &self,
        mut q: StreamQuery,
        agent: &str,
        titles: Option<&[String]>,
        mut emit: impl FnMut(Value) + Send,
    ) -> Result<(), Error> {
        let key = video_key(&mut q, agent, titles)?;
        if let Some(v) = self.cached_video(&key) {
            emit(json!({"state":"complete","pendingProviders":[],"availability":v}));
            return Ok(());
        }
        self.player(agent, titles)
            .progressively(q, &mut self.client(), |frame| {
                if frame["state"] == "complete" {
                    self.store_video(key.clone(), &frame["availability"])
                }
                emit(frame)
            })
            .await
    }
}
fn video_key(q: &mut StreamQuery, agent: &str, titles: Option<&[String]>) -> Result<String, Error> {
    q.validate()?;
    Ok(format!("video:{}", json!([q, agent.trim(), titles])))
}

fn video_ttl(v: &Value, now: i64) -> Duration {
    use time::{OffsetDateTime, format_description::well_known::Rfc3339};
    fn options(v: &Value) -> impl Iterator<Item = &Value> {
        v["options"].as_array().into_iter().flatten()
    }
    options(v)
        .chain(
            v["episodes"]
                .as_array()
                .into_iter()
                .flatten()
                .flat_map(options),
        )
        .filter_map(|o| o.get("expiresAt"))
        .map(|s| {
            s.as_str()
                .and_then(|s| OffsetDateTime::parse(s, &Rfc3339).ok())
                .map(|t| {
                    Duration::from_millis(
                        (t.unix_timestamp_nanos() / 1_000_000 - now as i128 - 1000).max(0) as u64,
                    )
                })
                .unwrap_or_default()
        })
        .min()
        .unwrap_or(FRESH)
}
