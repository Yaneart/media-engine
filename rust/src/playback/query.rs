use super::*;
use Namespace::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamQuery {
    pub r#type: MediaType,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub ids: ExternalIds,
    pub title: Option<String>,
    pub year: Option<u16>,
    pub anime_kind: Option<String>,
    pub season_number: Option<u32>,
    pub episode_number: Option<u32>,
    pub absolute_episode_number: Option<u32>,
    pub anime_release_episode: Option<ReleaseEpisode>,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseEpisode {
    pub release_index: usize,
    pub release_episode_number: u32,
    pub release_episode_counts: Vec<u32>,
}

/// Explicit per-host opt-ins for public iframe tokens and Filmix HTTP.
#[derive(Default)]
pub struct StreamingConfig {
    pub kodik: String,
    pub filmix: String,
    pub filmix_device: String,
    pub filmix_base: Option<String>,
    pub allow_filmix_http: bool,
    pub collaps: String,
    pub alloha: String,
    pub mirage: String,
    pub veoveo: String,
    pub allow_public_embed_tokens: bool,
}

impl StreamingConfig {
    pub(super) fn key(&self, p: &str) -> Option<&str> {
        let key = match p {
            "kodik-streaming" => &self.kodik,
            "filmix-streaming" => &self.filmix,
            "collaps-streaming" => &self.collaps,
            "alloha-streaming" if self.allow_public_embed_tokens => &self.alloha,
            "mirage-streaming" if self.allow_public_embed_tokens => &self.mirage,
            "veoveo-streaming" => &self.veoveo,
            "veoveo-embed" if self.allow_public_embed_tokens => &self.veoveo,
            "aderom-streaming" | "aniliberty-streaming" | "videohub-streaming" => return Some(""),
            _ => return None,
        }
        .trim();
        (!key.is_empty()).then_some(key)
    }
    fn eligible(&self, q: &StreamQuery) -> Vec<&'static str> {
        let episode = q.season_number.is_some()
            || q.episode_number.is_some()
            || q.absolute_episode_number.is_some();
        STREAM_PROVIDERS
            .into_iter()
            .filter(|&p| {
                self.key(p).is_some()
                    && match p {
                        "aderom-streaming" => q.r#type != MediaType::Movie && !episode,
                        "veoveo-embed" => !episode,
                        "filmix-streaming" => q.r#type != MediaType::Anime,
                        "aniliberty-streaming" => q.r#type == MediaType::Anime,
                        _ => true,
                    }
            })
            .collect()
    }
}
fn namespaces(p: &str) -> &'static [Namespace] {
    match p {
        "kodik-streaming" => &[Kinopoisk, Imdb, Shikimori],
        "alloha-streaming" | "mirage-streaming" => &[Kinopoisk, Imdb, Tmdb],
        "videohub-streaming" => &[Kinopoisk],
        "filmix-streaming" | "aniliberty-streaming" => &[],
        _ => &[Kinopoisk, Imdb],
    }
}
fn supported(p: &str, q: &StreamQuery) -> bool {
    let ids = namespaces(p);
    ids.is_empty() && q.title.is_some() || ids.iter().any(|k| q.ids.contains_key(k))
}
fn missing(providers: &[&str], q: &StreamQuery) -> BTreeSet<Namespace> {
    providers
        .iter()
        .filter(|p| !supported(p, q))
        .flat_map(|p| namespaces(p).iter().copied())
        .collect()
}

fn enrich(
    q: &mut StreamQuery,
    need: &BTreeSet<Namespace>,
    results: MetadataResponse<Vec<Metadata>>,
) {
    if results
        .warnings
        .iter()
        .any(|w| w["code"] == "EXTERNAL_ID_CONFLICT")
    {
        return;
    }
    let title = normalize_title(q.title.as_deref().unwrap_or_default());
    let matches: Vec<_> = results
        .data
        .iter()
        .map(|m| &m.item)
        .filter(|c| {
            c.r#type == q.r#type
                && !q
                    .ids
                    .iter()
                    .any(|(k, v)| c.ids.get(k).is_some_and(|s| s != v))
                && (q.ids.iter().any(|(k, v)| c.ids.get(k) == Some(v))
                    || q.year.is_some()
                        && q.year == c.year
                        && !title.is_empty()
                        && c.titles().any(|s| normalize_title(s) == title))
        })
        .collect();
    for k in need {
        let values: BTreeSet<_> = matches.iter().filter_map(|c| c.ids.get(k)).collect();
        if values.len() == 1 {
            q.ids.insert(*k, values.first().unwrap().to_string());
        }
    }
}

pub(super) struct Plan {
    pub query: Value,
    pub providers: Vec<&'static str>,
    pub degraded: bool,
}
impl StreamQuery {
    fn validate(&mut self) -> Result<(), Error> {
        self.title = self
            .title
            .take()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty());
        if self.title.is_none() && self.ids.is_empty()
            || self
                .title
                .as_ref()
                .is_some_and(|s| s.encode_utf16().count() > 300)
            || self.anime_kind.is_some() && self.r#type != MediaType::Anime
        {
            return Err(Error::InvalidQuery);
        }
        for (&k, v) in &mut self.ids {
            *v = normalize_id(k, &json!(v)).ok_or(Error::InvalidQuery)?
        }
        if self.anime_release_episode.is_some()
            && (self.r#type != MediaType::Anime
                || self.anime_kind.as_deref() == Some("movie")
                || self.season_number.is_none()
                || self.episode_number.is_none()
                || validated_release(&json!(self)).is_none())
        {
            return Err(Error::InvalidQuery);
        }
        Ok(())
    }

    pub(super) async fn prepare<
        F: FnMut(IdentityRequest) -> R,
        R: Future<Output = Result<Vec<u8>, Error>>,
    >(
        mut self,
        config: &StreamingConfig,
        metadata: &mut MetadataClient<F>,
    ) -> Result<Plan, Error> {
        self.validate()?;
        let mut providers = config.eligible(&self);
        let verify = self.r#type == MediaType::Anime
            && self.anime_kind.as_deref() != Some("movie")
            && self.season_number.is_some()
            && self.episode_number.is_some()
            && self.absolute_episode_number.is_some();
        let mut degraded = false;
        if verify || !missing(&providers, &self).is_empty() {
            let r = resolve_identity(
                self.r#type,
                &json!(self.ids),
                &metadata.identity_sources,
                &mut metadata.fetch,
            )
            .await?;
            self.ids = r.ids;
            if verify {
                degraded = !r.diagnostics.is_empty() || self.ids.is_empty();
                self.ids.retain(|k, v| {
                    let keep = !matches!(k, Imdb | Tmdb | Kinopoisk)
                        || r.provenance.iter().any(|e| {
                            e.source != "initial" && e.id.namespace == *k && e.id.value == *v
                        });
                    degraded |= !keep;
                    keep
                });
            }
            let need = missing(&providers, &self);
            degraded |= !need.is_empty();
            if !verify && !need.is_empty() && self.title.is_some() {
                let query = SearchQuery {
                    title: self.title.clone(),
                    r#type: Some(self.r#type),
                    year: self.year,
                    limit: Some(10),
                    ..Default::default()
                };
                match metadata.search(query).await {
                    Ok(results) => enrich(&mut self, &need, results),
                    Err(Error::Providers(_)) => {}
                    Err(e) => return Err(e),
                }
            }
        }
        providers.retain(|p| supported(p, &self));
        let mut query = json!(self);
        strip_null(&mut query);
        Ok(Plan {
            query,
            providers,
            degraded,
        })
    }
}
