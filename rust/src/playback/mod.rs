//! Streaming transport is supplied by the host. Requests may contain credentials.
use crate::*;
use serde_json::{Value, json};
use std::{collections::BTreeMap, future::Future};
use url::Url;
mod aderom;
mod aniliberty;
mod embeds;
mod filmix;
mod helpers;
mod kodik;
mod veoveo;
mod videohub;
use helpers::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StreamResponse {
    Json,
    Html,
    /// Close the response body. Report the final URL and MIME type.
    Manifest,
    /// Close the response body and return a non-null marker on success.
    Status,
}
/// A GET request. Never log the URL, which can contain a provider token.
#[derive(Clone)]
pub struct StreamRequest {
    pub provider: &'static str,
    pub url: Url,
    pub headers: BTreeMap<String, String>,
    pub optional_404: bool,
    pub response: StreamResponse,
}

struct Context<'a> {
    provider: &'static str,
    query: &'a Value,
    key: &'a str,
    user_agent: &'a str,
    filmix_base: Option<&'a str>,
    filmix_device: &'a str,
    titles: Option<&'a [String]>,
    video: Option<&'a runtime::Cache<256>>,
    now_ms: i64,
    partial: &'a (dyn Fn(Value) + Sync),
}

impl Context<'_> {
    fn get_json(&self, url: Url) -> StreamRequest {
        let mut req = self.get(url);
        req.headers
            .insert("Accept".into(), "application/json".into());
        req.headers.insert(
            "User-Agent".into(),
            "MediaEngine/2.0.1 (https://github.com/Yaneart/media-engine)".into(),
        );
        req
    }
    fn get(&self, url: Url) -> StreamRequest {
        StreamRequest {
            provider: self.provider,
            url,
            headers: BTreeMap::new(),
            optional_404: false,
            response: StreamResponse::Json,
        }
    }
    fn invalid(&self) -> Error {
        self.error(FailureCode::ProviderInvalidResponse)
    }
    fn error(&self, code: FailureCode) -> Error {
        Error::Providers(vec![Failure {
            provider: self.provider.into(),
            retryable: matches!(
                code,
                FailureCode::ProviderTimeout
                    | FailureCode::ProviderRateLimited
                    | FailureCode::ProviderUnavailable
            ),
            message: if code == FailureCode::ProviderUnauthorized {
                format!("Provider {:?} rejected the API credential.", self.provider)
            } else {
                "Streaming provider request failed".into()
            },
            code,
        }])
    }
    async fn lookup<F: Future<Output = Result<Value, Error>>>(
        &self,
        fetch: &impl Fn(StreamRequest) -> F,
    ) -> Result<Value, Error> {
        let mut result = match self.provider {
            "kodik-streaming" => kodik::lookup(self, fetch).await,
            "filmix-streaming" => filmix::lookup(self, fetch).await,
            "collaps-streaming" | "alloha-streaming" | "mirage-streaming" => {
                embeds::lookup(self, fetch).await
            }
            "aderom-streaming" => aderom::lookup(self, fetch).await,
            "aniliberty-streaming" => aniliberty::lookup(self, fetch).await,
            "veoveo-streaming" | "veoveo-embed" => veoveo::lookup(self, fetch).await,
            "videohub-streaming" => videohub::lookup(self, fetch).await,
            _ => Err(Error::InvalidQuery),
        }?;
        strip_null(&mut result);
        Ok(result)
    }
}

#[cfg(test)]
mod tests;
const STREAM_PROVIDERS: [&str; 10] = [
    "kodik-streaming",
    "filmix-streaming",
    "collaps-streaming",
    "alloha-streaming",
    "mirage-streaming",
    "aderom-streaming",
    "aniliberty-streaming",
    "veoveo-streaming",
    "veoveo-embed",
    "videohub-streaming",
];
mod merge;
mod query;
pub use query::{ReleaseEpisode, StreamQuery, StreamingConfig};
mod engine;
pub use engine::Playback;
