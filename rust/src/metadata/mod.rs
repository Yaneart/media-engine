//! Host supplies bounded HTTP and attaches credentials by source only to
//! tmdb-official (api_key) and shikimori-graphql (User-Agent).
use crate::*;
use MediaType::*;
use Namespace::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::future::Future;
use url::Url;
mod anime;
mod catalog;
mod engine;
mod fields;
mod rank;
use fields::*;
pub use fields::{Fields, Metadata, Rating};
use rank::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MetadataProvider {
    Official,
    Graphql,
    Addon,
    Cinemeta,
    Shiki,
    Ani,
    Maze,
    Wiki,
}
use MetadataProvider::*;
pub const METADATA_PROVIDERS: [MetadataProvider; 8] =
    [Official, Graphql, Addon, Cinemeta, Shiki, Ani, Maze, Wiki];
impl MetadataProvider {
    pub fn name(self) -> &'static str {
        match self {
            Official => "tmdb-official",
            Graphql => "shikimori-graphql",
            Addon => "tmdb",
            Cinemeta => "cinemeta",
            Shiki => "shikimori",
            Ani => "anilist",
            Maze => "tvmaze",
            Wiki => "wikidata",
        }
    }
    pub(crate) fn primary(self) -> bool {
        matches!(self, Official | Graphql)
    }
    fn types(self) -> &'static [MediaType] {
        match self {
            Graphql | Shiki | Ani => &[Anime],
            Maze => &[Series],
            _ => &[Movie, Series],
        }
    }
    fn supports(self, kind: Option<MediaType>, ids: &ExternalIds) -> bool {
        let keys: &[_] = match self {
            Official | Addon => &[Tmdb, Imdb],
            Graphql | Shiki => &[Shikimori, MyAnimeList],
            Ani => &[AniList, MyAnimeList],
            _ => &[Imdb],
        };
        kind.is_none_or(|k| self.types().contains(&k))
            && (ids.is_empty() || keys.iter().any(|k| ids.contains_key(k)))
    }
    fn error(self, code: FailureCode) -> Error {
        Error::Providers(vec![Failure {
            provider: self.name().into(),
            retryable: matches!(
                code,
                FailureCode::ProviderUnavailable
                    | FailureCode::ProviderRateLimited
                    | FailureCode::ProviderTimeout
            ),
            code,
            message: "Metadata request failed".into(),
        }])
    }
    fn invalid(self) -> Error {
        self.error(FailureCode::ProviderInvalidResponse)
    }
}

#[derive(Debug, Deserialize, Clone, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct SearchQuery {
    pub title: Option<String>,
    pub r#type: Option<MediaType>,
    pub language: Option<String>,
    pub genre: Option<String>,
    pub year: Option<u16>,
    pub minimum_rating: Option<f64>,
    pub offset: usize,
    pub limit: Option<usize>,
}
#[derive(Debug, Deserialize, Default)]
#[serde(default)]
pub struct DetailsQuery {
    pub ids: ExternalIds,
    pub r#type: Option<MediaType>,
    pub language: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MetadataResponse<T> {
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub cached: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub stale: bool,
    pub data: T,
    pub providers: Providers,
    pub counts: BTreeMap<&'static str, usize>,
    pub identities: Vec<Resolution>,
    pub warnings: Vec<Value>,
}
impl DetailsQuery {
    pub(crate) fn primary(&self, providers: &[MetadataProvider]) -> bool {
        providers
            .iter()
            .any(|p| p.primary() && p.supports(self.r#type, &self.ids))
    }
}
impl<T> MetadataResponse<T> {
    fn new(data: T) -> Self {
        Self {
            cached: false,
            stale: false,
            data,
            providers: Providers {
                requested: vec![],
                successful: vec![],
                failed: vec![],
            },
            counts: BTreeMap::new(),
            identities: vec![],
            warnings: vec![],
        }
    }
    fn record<R>(
        &mut self,
        p: MetadataProvider,
        result: Result<R, Error>,
    ) -> Result<Option<R>, Error> {
        if !self.providers.requested.iter().any(|v| v == p.name()) {
            self.providers.requested.push(p.name().into());
        }
        match result {
            Ok(data) => {
                if !self.providers.successful.iter().any(|v| v == p.name()) {
                    self.providers.successful.push(p.name().into());
                }
                Ok(Some(data))
            }
            Err(Error::Providers(errors)) => {
                self.providers.failed.extend(errors);
                Ok(None)
            }
            Err(e) => Err(e),
        }
    }
    fn finish(self) -> Result<Self, Error> {
        if self.providers.successful.is_empty() && !self.providers.failed.is_empty() {
            Err(Error::Providers(self.providers.failed))
        } else {
            Ok(self)
        }
    }
}

pub struct MetadataClient<F> {
    pub(crate) engine: Option<Engine>,
    pub fetch: F,
    pub providers: Vec<MetadataProvider>,
    pub identity_sources: Vec<IdentitySource>,
    pub tmdb_configured: bool,
    pub shikimori_configured: bool,
}
impl<F, R> MetadataClient<F>
where
    F: FnMut(IdentityRequest) -> R,
    R: Future<Output = Result<Vec<u8>, Error>>,
{
    pub fn new(fetch: F) -> Self {
        Self {
            engine: None,
            fetch,
            providers: METADATA_PROVIDERS.to_vec(),
            identity_sources: IDENTITY_SOURCES.to_vec(),
            tmdb_configured: false,
            shikimori_configured: false,
        }
    }
    async fn request(
        &mut self,
        p: MetadataProvider,
        path: &str,
        params: Value,
        body: Option<Value>,
    ) -> Result<Value, Error> {
        if p == Official && !self.tmdb_configured || p == Graphql && !self.shikimori_configured {
            return Err(p.error(FailureCode::ProviderUnauthorized));
        }
        let mut url = Url::parse(path).map_err(|_| Error::InvalidQuery)?;
        if let Some(map) = params.as_object() {
            for (key, v) in map {
                if !v.is_null() {
                    url.query_pairs_mut().append_pair(key, &scalar(v));
                }
            }
        }
        let max_bytes = 2 * 1024 * 1024;
        let bytes = (self.fetch)(IdentityRequest {
            source: p.name(),
            url: url.into(),
            body,
            user_agent: matches!(p, Shiki | Wiki | Maze)
                .then_some("MediaEngine/2.0.1 (https://github.com/Yaneart/media-engine)"),
            max_bytes,
        })
        .await?;
        if bytes.len() > max_bytes {
            return Err(p.error(FailureCode::ProviderResponseTooLarge));
        }
        serde_json::from_slice(&bytes).map_err(|_| p.invalid())
    }
    async fn get(
        &mut self,
        p: MetadataProvider,
        path: &str,
        params: Value,
    ) -> Result<Value, Error> {
        self.request(p, path, params, None).await
    }
    async fn graphql(
        &mut self,
        p: MetadataProvider,
        query: &str,
        mut variables: Value,
    ) -> Result<Value, Error> {
        let endpoint = match p {
            Ani => "https://graphql.anilist.co/",
            Shiki => "https://shikimori.one/api/graphql",
            _ => "https://shikimori.io/api/graphql",
        };
        if let Some(vars) = variables.as_object_mut() {
            vars.retain(|_, v| !v.is_null())
        }
        let response = self
            .request(
                p,
                endpoint,
                Value::Null,
                Some(json!({"query":query,"variables":variables})),
            )
            .await?;
        if let Some(errors) = response
            .get("errors")
            .filter(|e| e.as_array().is_none_or(|a| !a.is_empty()))
        {
            let msg = errors.to_string().to_lowercase();
            return Err(p.error(
                if ["429", "rate limit", "rate_limit", "too many requests"]
                    .iter()
                    .any(|s| msg.contains(s))
                {
                    FailureCode::ProviderRateLimited
                } else if msg.contains("internal server") || msg.contains("unavailable") {
                    FailureCode::ProviderUnavailable
                } else {
                    FailureCode::ProviderInvalidResponse
                },
            ));
        }
        if !response["data"].is_object() {
            return Err(p.invalid());
        }
        Ok(response["data"].clone())
    }
}
fn scalar(v: &Value) -> String {
    v.as_str()
        .map(String::from)
        .unwrap_or_else(|| v.to_string())
}
fn list(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn string(v: &Value) -> Option<String> {
    Some(v.as_str()?.trim())
        .filter(|s| !s.is_empty())
        .map(String::from)
}
fn number(v: &Value) -> Option<u32> {
    u32::try_from(v.as_u64()?).ok().filter(|n| *n > 0)
}
fn image(v: &Value) -> Option<String> {
    let u = Url::parse(v.as_str()?).ok()?;
    (u.scheme() == "https" && u.username().is_empty() && u.password().is_none()).then(|| u.into())
}
fn array(p: MetadataProvider, v: &Value) -> Result<&[Value], Error> {
    v.as_array().map(Vec::as_slice).ok_or_else(|| p.invalid())
}
fn optional<T: Default>(result: Result<T, Error>) -> Result<T, Error> {
    match result {
        Err(Error::Providers(_)) => Ok(T::default()),
        other => other,
    }
}
fn valid_ids(ids: &ExternalIds) -> bool {
    !ids.is_empty()
        && ids
            .iter()
            .all(|(&k, v)| normalize_id(k, &json!(v)).as_ref() == Some(v))
}
