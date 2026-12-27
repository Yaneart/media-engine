//! Provider contracts for yaneMedia. The host owns network access and cancellation.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

mod runtime;
pub use runtime::{Engine, EngineConfig};
mod related;
pub use related::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Namespace {
    Imdb,
    Tmdb,
    Kinopoisk,
    Tvdb,
    Wikidata,
    Shikimori,
    MyAnimeList,
    AniList,
    WorldArt,
}
pub type ExternalIds = BTreeMap<Namespace, String>;

#[derive(Debug, Clone, Serialize)]
pub struct Source {
    pub provider: String,
    pub ids: ExternalIds,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FailureCode {
    ProviderError,
    ProviderTimeout,
    ProviderUnauthorized,
    ProviderRateLimited,
    ProviderUnavailable,
    ProviderInvalidResponse,
    ProviderResponseTooLarge,
    ProviderNotSupported,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Failure {
    pub provider: String,
    pub code: FailureCode,
    pub retryable: bool,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    InvalidQuery,
    Providers(Vec<Failure>),
    Cancelled,
}

#[derive(Debug, Clone, Serialize)]
pub struct Providers {
    pub requested: Vec<String>,
    pub successful: Vec<String>,
    pub failed: Vec<Failure>,
}

/// Partial responses carry usable data alongside providers.failed.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Meta {
    pub providers: Providers,
    pub cached: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stale: Option<bool>,
    pub took_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MediaType {
    Movie,
    Series,
    Anime,
}

mod identity;
mod merge;
pub use identity::*;
pub use merge::*;

mod metadata;
pub use metadata::*;
mod seasons;
pub use seasons::*;

mod playback;
pub use playback::*;
