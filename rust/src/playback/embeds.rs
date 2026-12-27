use super::*;
use std::collections::{BTreeMap, HashSet};

pub(super) fn text(v: &Value) -> Option<&str> {
    let s = v.as_str()?.trim();
    (!s.is_empty()).then(|| &s[..s.floor_char_boundary(8192)])
}

pub(super) fn scalar(v: &Value) -> Option<String> {
    v.as_str()
        .map(str::to_owned)
        .or_else(|| v.as_u64().map(|n| n.to_string()))
}

fn external_id(source: &str, v: &Value) -> Option<String> {
    let id = scalar(v)?;
    if source == "imdb" {
        let n = id.strip_prefix("tt").unwrap_or(&id);
        return ((7..=10).contains(&n.len()) && n.bytes().all(|c| c.is_ascii_digit()))
            .then(|| format!("tt{n}"));
    }
    (!id.starts_with('0') && (1..=12).contains(&id.len()) && id.bytes().all(|c| c.is_ascii_digit()))
        .then_some(id)
}

pub(super) fn identity(q: &Value, tmdb: bool) -> Option<(&'static str, &str)> {
    ["kinopoisk", "imdb", "tmdb"]
        .into_iter()
        .take(if tmdb { 3 } else { 2 })
        .find_map(|source| {
            let raw = &q["ids"][source];
            let id = raw.as_str()?;
            (external_id(source, raw)? == id).then_some((source, id))
        })
}

pub(super) fn matches_ids(q: &Value, item: &Value, source: &str, fields: [&str; 3]) -> bool {
    ["kinopoisk", "imdb", "tmdb"]
        .into_iter()
        .zip(fields)
        .all(
            |(key, field)| match (q["ids"][key].as_str(), external_id(key, &item[field])) {
                (Some(expected), Some(actual)) => expected == actual,
                _ => key != source,
            },
        )
}

// JavaScript enumerates integer properties numerically, including translation IDs.
fn entries(v: &Value, array_expected: bool) -> Vec<(&str, &Value)> {
    if array_expected != v.is_array() {
        return Vec::new();
    }
    if let Some(array) = v.as_array() {
        return array.iter().map(|value| ("", value)).collect();
    }
    let mut pairs: Vec<_> = v
        .as_object()
        .into_iter()
        .flatten()
        .map(|(k, v)| (k.as_str(), v))
        .collect();
    pairs.sort_by_key(|(k, _)| k.parse::<u32>().unwrap_or(u32::MAX));
    pairs
}

fn number(v: &Value, fallback: &str) -> Option<u32> {
    scalar(v).as_deref().unwrap_or(fallback).parse().ok()
}

fn catalog(item: &Value, collaps: bool) -> Vec<((u32, u32), &Value)> {
    let mut rows = Vec::new();
    for (sk, season) in entries(&item["seasons"], collaps).into_iter().take(100) {
        let Some(s) = number(&season["season"], sk) else {
            continue;
        };
        for (ek, episode) in entries(&season["episodes"], collaps).into_iter().take(2000) {
            let Some(e) = number(&episode["episode"], ek).filter(|&n| n > 0) else {
                continue;
            };
            if episode.is_object() && (!collaps || text(&episode["iframe_url"]).is_some()) {
                rows.push(((s, e), episode));
            }
        }
    }
    rows
}

// Decode the whole URL once, including escaped path and fragment characters.
fn decoded_url(url: &str) -> Option<String> {
    let mut bytes = url.bytes();
    let mut decoded = Vec::with_capacity(url.len());
    while let Some(c) = bytes.next() {
        decoded.push(if c == b'%' {
            let hi = (bytes.next()? as char).to_digit(16)?;
            let lo = (bytes.next()? as char).to_digit(16)?;
            (hi * 16 + lo) as u8
        } else {
            c
        });
    }
    String::from_utf8(decoded).ok()
}

pub(super) struct Player<'a> {
    pub label: &'a str,
    pub id: &'a str,
    pub source: &'a str,
    pub lookup: &'a str,
}

impl Player<'_> {
    pub fn option(&self, provider: &str, url: &str, suffix: &str) -> Value {
        json!({"id":format!("{provider}:{}:{}:{}:{suffix}",self.source,self.lookup,self.id),
            "provider":provider,"player":{"kind":"embed","label":self.label,"providerPlayerId":self.id},
            "access":{"url":url},"sourceUrl":url,"discovery":"direct","availability":"unknown"})
    }

    fn options(
        &self,
        ctx: &Context<'_>,
        item: &Value,
        episode: Option<((u32, u32), &Value)>,
    ) -> Result<Vec<Value>, Error> {
        let q = ctx.query;
        let collaps = self.label == "Collaps";
        let raw = episode.map_or(item, |(_, row)| row);
        let key = if episode.is_some() {
            "translation"
        } else {
            "translation_iframe"
        };
        let url_field = if collaps { "iframe_url" } else { "iframe" };
        let mut variants = Vec::new();
        if text(&raw[url_field]).is_some() {
            variants.push(("", raw));
        }
        if !collaps {
            variants.extend(
                entries(&raw[key], false)
                    .into_iter()
                    .take(32)
                    .filter(|(_, row)| text(&row["iframe"]).is_some()),
            );
        }
        let mut seen = HashSet::new();
        let mut options = Vec::new();
        for (id, v) in variants.into_iter().take(32) {
            let Some(raw_url) = text(&v[url_field]) else {
                continue;
            };
            let url = if raw_url.starts_with("//") {
                format!("https:{raw_url}")
            } else {
                raw_url.to_owned()
            };
            let Some(url) = output_url(&url).filter(|s| s.starts_with("https://")) else {
                continue;
            };
            let Some(decoded) = decoded_url(&url) else {
                continue;
            };
            if collaps && (url.contains(ctx.key) || decoded.contains(ctx.key)) {
                return Err(ctx.error(FailureCode::ProviderUnauthorized));
            }
            if !seen.insert(url.clone()) {
                continue;
            }
            let suffix = if id.is_empty() { "0" } else { id };
            let suffix = episode.map_or_else(
                || suffix.to_owned(),
                |((s, e), _)| format!("{s}:{e}:{suffix}"),
            );
            let mut option = self.option(ctx.provider, &url, &suffix);
            if !id.is_empty()
                && let Some(title) = text(&v["name"]).or_else(|| text(&v["translation"]))
            {
                option["translation"] = json!({"id":id,"title":title,"type":"unknown"});
            }
            if let Some(label) = text(if collaps {
                &item["quality"]
            } else {
                &v["quality"]
            }) {
                option["quality"] = json!({"label":label});
            }
            if let Some(((s, e), _)) = episode {
                option["episode"] = if q["episodeNumber"].is_null() {
                    json!({"seasonNumber":s,"episodeNumber":e})
                } else {
                    json!({"seasonNumber":q["seasonNumber"],"episodeNumber":q["episodeNumber"],"absoluteEpisodeNumber":q["absoluteEpisodeNumber"]})
                };
            }
            options.push(option);
        }
        Ok(options)
    }
}

pub(super) fn result(
    ctx: &Context<'_>,
    title: Option<&str>,
    options: Vec<Value>,
    episodes: Vec<Value>,
) -> Value {
    if options.is_empty() {
        return Value::Null;
    }
    let q = ctx.query;
    json!({"item":{"type":q["type"],"title":q["title"].as_str().or(title),"year":q["year"],"ids":q["ids"]},
        "sourceProviders":[{"provider":ctx.provider,"url":options[0]["sourceUrl"],"ids":q["ids"]}],
        "options":options,"episodes":(!episodes.is_empty()).then_some(episodes)})
}

pub(super) async fn lookup<F: Future<Output = Result<Value, Error>>>(
    ctx: &Context<'_>,
    fetch: &impl Fn(StreamRequest) -> F,
) -> Result<Value, Error> {
    let q = ctx.query;
    let (label, base) = match ctx.provider {
        "collaps-streaming" => ("Collaps", "https://apicollaps.cc/list"),
        "alloha-streaming" => ("Alloha", "https://api.alloha.tv/"),
        _ => ("Mirage", "https://api.apbugall.org/"),
    };
    let collaps = label == "Collaps";
    let Some((source, id)) = identity(q, !collaps) else {
        return Ok(Value::Null);
    };
    let target = q["seasonNumber"].as_u64().zip(q["episodeNumber"].as_u64());
    if q["episodeNumber"] == 0
        || q["absoluteEpisodeNumber"] == 0
        || target.is_none()
            && ["seasonNumber", "episodeNumber", "absoluteEpisodeNumber"]
                .iter()
                .any(|k| !q[*k].is_null())
    {
        return Ok(Value::Null);
    }
    if ctx.key.is_empty() {
        return Err(ctx.error(FailureCode::ProviderUnauthorized));
    }
    let mut url = Url::parse(base).unwrap();
    if collaps {
        url.query_pairs_mut()
            .append_pair(&format!("{source}_id"), id.trim_start_matches("tt"))
            .append_pair("limit", "64");
    } else {
        url.query_pairs_mut()
            .append_pair(if source == "kinopoisk" { "kp" } else { source }, id);
    }
    url.query_pairs_mut().append_pair("token", ctx.key);
    let mut request = ctx.get_json(url);
    request.optional_404 = true;
    let body = fetch(request).await?;
    if body.is_null() {
        return Ok(Value::Null);
    }
    let items = if collaps {
        body["results"]
            .as_array()
            .ok_or_else(|| ctx.invalid())?
            .as_slice()
    } else {
        if body["status"] == "error" {
            let info = body["error_info"].as_str().unwrap_or("");
            if info == "not movie" {
                return Ok(Value::Null);
            }
            if info.to_lowercase().contains("token") {
                return Err(ctx.error(FailureCode::ProviderUnauthorized));
            }
        }
        if body["status"] != "success" {
            return Err(ctx.invalid());
        }
        std::slice::from_ref(&body["data"])
    };
    let movie = q["type"] == "movie" || q["type"] == "anime" && q["animeKind"] == "movie";
    let mut title = None;
    let mut options = Vec::new();
    let mut episodes = BTreeMap::new();
    for item in items.iter().take(64) {
        let (serial, fields, player_id) = if collaps {
            let serial = match item["type"].as_str() {
                Some("film" | "anime-film" | "cartoon") => false,
                Some("series" | "anime-series" | "cartoon-series") => true,
                _ => return Err(ctx.invalid()),
            };
            (
                serial,
                ["kinopoisk_id", "imdb_id", ""],
                scalar(&item["id"]).unwrap_or_else(|| "undefined".into()),
            )
        } else {
            let category = number(&item["category"], "")
                .filter(|v| (1..=7).contains(v))
                .ok_or_else(|| ctx.invalid())?;
            (
                matches!(category, 2 | 4 | 6 | 7),
                ["id_kp", "id_imdb", "id_tmdb"],
                text(&item["token_movie"]).unwrap_or(id).into(),
            )
        };
        if player_id.len() > 8192 {
            return Err(ctx.invalid());
        }
        if movie == serial || !matches_ids(q, item, source, fields) {
            continue;
        }
        title = title.or_else(|| text(&item["name"]));
        let player = Player {
            label,
            id: &player_id,
            source,
            lookup: id,
        };
        let rows = catalog(item, collaps);
        let selected = if target.is_some() && q["type"] == "anime" && !movie {
            let Some((s, e)) =
                verify_anime(q, &rows.iter().map(|(pos, _)| *pos).collect::<Vec<_>>())
            else {
                continue;
            };
            Some((u64::from(s), u64::from(e)))
        } else {
            target
        };
        if target.is_none() {
            options.extend(player.options(ctx, item, None)?);
        }
        for row @ ((s, e), _) in rows.into_iter().take(2000) {
            let pos = (u64::from(s), u64::from(e));
            if selected.is_some_and(|p| p != pos) {
                continue;
            }
            let mapped = player.options(ctx, item, Some(row))?;
            if mapped.is_empty() {
                continue;
            }
            if target.is_some() {
                options.extend_from_slice(&mapped)
            }
            episodes
                .entry(target.unwrap_or(pos))
                .or_insert_with(Vec::new)
                .extend(mapped);
        }
    }
    let mut unique: Vec<Value> = Vec::new();
    for option in options {
        if let Some(old) = unique
            .iter_mut()
            .find(|old| old["sourceUrl"] == option["sourceUrl"])
        {
            *old = option
        } else if unique.len() < 64 {
            unique.push(option)
        }
    }
    let episodes = episodes
        .into_iter()
        .map(|((s, e), opts)| json!({"seasonNumber":s,"episodeNumber":e,"options":opts}))
        .collect();
    let output = result(ctx, title, unique, episodes);
    if collaps && output.to_string().contains(ctx.key) {
        return Err(ctx.invalid());
    }
    Ok(output)
}
