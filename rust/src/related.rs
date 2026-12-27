use crate::{
    Error, ExternalIds, Failure, FailureCode, MediaType, Meta, Namespace, Providers, Source,
};
use serde::{Deserialize, Serialize};
use std::future::Future;

const PROVIDER: &str = "shikimori";

#[derive(Debug, Serialize, Deserialize)]
pub struct RelatedQuery {
    pub ids: ExternalIds,
    pub r#type: MediaType,
    pub language: String,
    pub limit: u8,
}

#[derive(Debug, Serialize)]
pub struct RelatedResponse {
    pub query: RelatedQuery,
    pub relations: Vec<Relation>,
    pub meta: Meta,
}

#[derive(Debug, Clone, Serialize)]
pub struct Relation {
    pub kind: String,
    pub item: RelatedItem,
    pub sources: Vec<Source>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RelatedItem {
    pub id: String,
    pub r#type: MediaType,
    pub ids: ExternalIds,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub original_title: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub alternative_titles: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub year: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub release_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub anime_kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub episodes_count: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<&'static str>,
}

#[derive(Deserialize)]
struct Entry {
    relation: Option<String>,
    anime: Option<Anime>,
}

#[derive(Deserialize)]
struct Anime {
    #[serde(default)]
    id: serde_json::Value,
    name: Option<String>,
    russian: Option<String>,
    aired_on: Option<String>,
    episodes: Option<i64>,
    episodes_aired: Option<i64>,
    kind: Option<String>,
    status: Option<String>,
}

fn map_entry(entry: Entry) -> Option<Relation> {
    let anime = entry.anime?;
    let id = anime.id.as_u64().filter(|id| *id > 0)?;
    let ids = ExternalIds::from([(Namespace::Shikimori, id.to_string())]);
    let label = entry.relation.unwrap_or_default().to_ascii_lowercase();
    let kind = label
        .split(|c: char| c.is_whitespace() || c == '-')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("_");
    let kind = match kind.as_str() {
        "adaptation"
        | "alternative_setting"
        | "alternative_version"
        | "character"
        | "full_story"
        | "parent_story"
        | "prequel"
        | "sequel"
        | "side_story"
        | "spin_off"
        | "summary" => kind,
        _ => "other".into(),
    };
    let title = anime
        .russian
        .filter(|s| !s.is_empty())
        .or_else(|| anime.name.clone().filter(|s| !s.is_empty()))
        .unwrap_or_else(|| format!("Shikimori anime {id}"));
    let alternative_titles = anime
        .name
        .iter()
        .filter(|s| !s.is_empty() && **s != title)
        .cloned()
        .collect();
    let release_date = anime.aired_on.filter(|s| !s.is_empty());
    let year = release_date.as_ref().and_then(|s| s.get(..4)?.parse().ok());
    let status = match anime.status.as_deref() {
        Some("anons") => Some("announced"),
        Some("ongoing") => Some("ongoing"),
        Some("released") => Some("ended"),
        _ => None,
    };
    let anime_kind = anime
        .kind
        .filter(|s| !s.is_empty())
        .map(|kind| match kind.as_str() {
            "tv" | "movie" | "ova" | "ona" | "special" | "music" => kind,
            _ => "unknown".into(),
        });
    Some(Relation {
        kind,
        sources: vec![Source {
            provider: PROVIDER.into(),
            ids: ids.clone(),
            url: format!("https://shikimori.one/animes/{id}"),
        }],
        item: RelatedItem {
            id: format!("shikimori:anime:{id}"),
            r#type: MediaType::Anime,
            ids,
            title,
            original_title: anime.name,
            alternative_titles,
            year,
            release_date,
            anime_kind,
            episodes_count: anime
                .episodes
                .max(anime.episodes_aired)
                .and_then(|n| u32::try_from(n).ok())
                .filter(|n| *n > 0),
            status,
        },
    })
}

/// Single-provider Russian anime lookup. Supply a monotonic millisecond clock
/// and an HTTPS GET returning bounded response bytes. Dropping the returned
/// future drops the in-flight GET. The transport must not detach the request.
pub async fn get_related_media<F>(
    query: RelatedQuery,
    now_ms: impl Fn() -> u64,
    get: impl FnOnce(String) -> F,
) -> Result<RelatedResponse, Error>
where
    F: Future<Output = Result<Vec<u8>, Error>>,
{
    let id = query
        .ids
        .get(&Namespace::Shikimori)
        .ok_or(Error::InvalidQuery)?;
    if query.r#type != MediaType::Anime
        || query.language != "ru"
        || query.limit > 100
        || id.is_empty()
        || !id.bytes().all(|b| b.is_ascii_digit())
        || id.parse::<u64>().unwrap_or(0) == 0
    {
        return Err(Error::InvalidQuery);
    }
    let start = now_ms();
    let bytes = get(format!("https://shikimori.one/api/animes/{id}/related")).await?;
    let (relations, _) = decode_related(&bytes, query.limit)?;
    Ok(RelatedResponse {
        query,
        relations,
        meta: Meta {
            providers: Providers {
                requested: vec![PROVIDER.into()],
                successful: vec![PROVIDER.into()],
                failed: vec![],
            },
            took_ms: now_ms().saturating_sub(start),
            cached: false,
            stale: None,
        },
    })
}

pub(crate) fn decode_related(bytes: &[u8], limit: u8) -> Result<(Vec<Relation>, usize), Error> {
    let invalid_response = |_| {
        Error::Providers(vec![Failure {
            provider: PROVIDER.into(),
            code: FailureCode::ProviderInvalidResponse,
            retryable: false,
            message: "Invalid Shikimori relations".into(),
        }])
    };
    let entries: Vec<serde_json::Value> =
        serde_json::from_slice(bytes).map_err(invalid_response)?;
    let mut relations: Vec<Relation> = Vec::new();
    let mut count = 0;
    for value in entries.into_iter().take(limit.into()) {
        let entry = serde_json::from_value(value).map_err(invalid_response)?;
        let Some(relation) = map_entry(entry) else {
            continue;
        };
        count += 1;
        if let Some(prev) = relations
            .iter_mut()
            .find(|r| r.kind == relation.kind && r.item.ids == relation.item.ids)
        {
            for title in relation.item.alternative_titles {
                if !prev.item.alternative_titles.contains(&title) {
                    prev.item.alternative_titles.push(title);
                }
            }
        } else {
            relations.push(relation);
        }
    }
    Ok((relations, count))
}
