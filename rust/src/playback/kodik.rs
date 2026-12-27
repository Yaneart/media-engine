use super::*;
use std::collections::{BTreeMap, BTreeSet};

const SOURCE: &str = "https://kodik-api.com/search";

fn text(v: &Value, max: usize) -> Option<&str> {
    v.as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.encode_utf16().count() <= max)
}

fn identifier(v: &Value) -> Option<String> {
    v.as_u64()
        .filter(|n| (1..=9007199254740991).contains(n))
        .map(|n| n.to_string())
        .or_else(|| text(v, 100).map(str::to_owned))
}

fn valid_id(key: &str, id: &str) -> bool {
    let digits = if key == "imdb" {
        let Some(d) = id.strip_prefix("tt") else {
            return false;
        };
        if d.len() < 5 {
            return false;
        }
        d
    } else {
        id
    };
    (1..=12).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit())
}

fn matched_ids(row: &Value, q: &Value) -> Option<Value> {
    let kind = row["type"].as_str()?.trim();
    let matches = match q["type"].as_str()? {
        "movie" => matches!(
            kind,
            "foreign-movie" | "russian-movie" | "soviet-cartoon" | "foreign-cartoon"
        ),
        "series" => matches!(
            kind,
            "foreign-serial" | "russian-serial" | "cartoon-serial" | "documentary-serial"
        ),
        _ if q["animeKind"] == "movie" => kind == "anime",
        _ => kind == "anime-serial",
    };
    if !matches {
        return None;
    }
    let mut ids = json!({});
    let mut observed = false;
    for key in ["kinopoisk", "imdb", "shikimori"] {
        let Some(id) = identifier(&row[format!("{key}_id")]).filter(|s| valid_id(key, s)) else {
            continue;
        };
        if let Some(expected) = q["ids"][key].as_str() {
            if expected != id {
                return None;
            }
            observed = true;
        }
        ids[key] = json!(id);
    }
    observed.then_some(ids)
}

fn positive(s: &str) -> Option<u32> {
    (s.len() <= 6 && !s.starts_with('0') && s.bytes().all(|b| b.is_ascii_digit()))
        .then(|| s.parse().ok())?
}

fn coordinates(v: &Value, limit: usize) -> impl Iterator<Item = (u32, &Value)> {
    let mut pairs = v
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(k, v)| Some((positive(k)?, v)))
        .collect::<Vec<_>>();
    pairs.sort_unstable_by_key(|(n, _)| *n);
    pairs.into_iter().take(limit)
}

fn access(row: &Value, q: &Value) -> Option<(String, Option<u32>)> {
    let (link, season) = if q["episodeNumber"].is_null() {
        (text(&row["link"], 8192)?, None)
    } else {
        let mut links = BTreeMap::new();
        for (s, season) in coordinates(&row["seasons"], 100) {
            for (e, v) in coordinates(&season["episodes"], 2000) {
                if let Some(link) = text(v, 8192) {
                    links.insert((s, e), link);
                }
            }
        }
        let coordinate = if q["type"] == "anime" {
            let catalog = links.keys().copied().collect::<Vec<_>>();
            verify_anime(q, &catalog).or_else(|| local_coordinate(q, &catalog))?
        } else {
            (
                q["seasonNumber"].as_u64()?.try_into().ok()?,
                q["episodeNumber"].as_u64()?.try_into().ok()?,
            )
        };
        (*links.get(&coordinate)?, Some(coordinate.0))
    };
    let url = if link.starts_with("//") {
        output_url(&format!("https:{link}"))?
    } else {
        output_url(link)?
    };
    Some((url, season))
}

// A split release sometimes has a single complete season with a noncanonical key.
fn local_coordinate(q: &Value, catalog: &[(u32, u32)]) -> Option<(u32, u32)> {
    let episode = release_episode(q)?;
    let release = &q["animeReleaseEpisode"];
    let count =
        release["releaseEpisodeCounts"][release["releaseIndex"].as_u64()? as usize].as_u64()?;
    let mut matches = catalog.chunk_by(|a, b| a.0 == b.0).filter(|group| {
        group.len() as u64 == count && group.last().is_some_and(|(_, e)| u64::from(*e) == count)
    });
    let season = matches.next()?[0].0;
    matches.next().is_none().then_some((season, episode))
}

fn quality(label: &str) -> Value {
    let height = label.match_indices(['p', 'P']).find_map(|(i, _)| {
        if label.as_bytes().get(i + 1).is_some_and(u8::is_ascii_digit) {
            return None;
        }
        let digits = label[..i].rsplit(|c: char| !c.is_ascii_digit()).next()?;
        (3..=4)
            .contains(&digits.len())
            .then(|| digits.parse::<u32>().ok())?
    });
    json!({"label":label,"height":height})
}

fn blocked(v: &Value, season: u32) -> bool {
    let key = season.to_string();
    if let Some(values) = v.as_array() {
        return values.iter().any(|entry| entry == season || *entry == key);
    }
    let flag = &v[key];
    !flag.is_null() && flag != false && flag != 0 && flag != ""
}

fn map(ctx: &Context<'_>, rows: &[Value]) -> Result<Value, Error> {
    let provider = ctx.provider;
    let q = ctx.query;
    let mut item = None;
    let mut options = vec![];
    let mut seen = BTreeSet::new();
    let mut valid = false;
    for row in rows.iter().take(100) {
        let tr = &row["translation"];
        let (Some(id), Some(_), Some(_), Some(title), Some(team)) = (
            text(&row["id"], 100),
            text(&row["type"], 100),
            text(&row["link"], 8192),
            text(&row["title"], 500),
            text(&tr["title"], 500),
        ) else {
            continue;
        };
        valid = true;
        let Some(ids) = matched_ids(row, q) else {
            continue;
        };
        item.get_or_insert_with(|| {
            json!({
                "type":q["type"],"title":title,"originalTitle":text(&row["title_orig"],500),
                "year":row["year"].as_u64().filter(|n|(1800..=3000).contains(n)),"ids":ids
            })
        });
        let Some((url, season)) = access(row, q) else {
            continue;
        };
        let translation = identifier(&tr["id"]);
        if !seen.insert((
            url.clone(),
            translation.clone().unwrap_or_else(|| team.to_owned()),
        )) {
            continue;
        }
        let kind = match text(&tr["type"], 100).map(str::to_lowercase).as_deref() {
            Some("voice") => "voiceover",
            Some("subtitles") => "subtitles",
            _ => "unknown",
        };
        let availability = if row["blocked_countries"]
            .as_array()
            .is_some_and(|a| a.iter().take(100).any(|c| text(c, 100).is_some()))
        {
            "region_locked"
        } else if season.is_some_and(|s| blocked(&row["blocked_seasons"], s)) {
            "temporarily_unavailable"
        } else {
            "available"
        };
        let episode = season.map(|_| {
            json!({
                "seasonNumber":q["seasonNumber"],
                "episodeNumber":q["episodeNumber"],
                "absoluteEpisodeNumber":q["absoluteEpisodeNumber"]
            })
        });
        let suffix = if episode.is_some() {
            format!(
                ":s{}:e{}:a{}",
                q["seasonNumber"],
                q["episodeNumber"],
                q["absoluteEpisodeNumber"]
                    .as_u64()
                    .map(|n| n.to_string())
                    .unwrap_or_default()
            )
        } else {
            String::new()
        };
        options.push(json!({
            "id":format!("{provider}:{id}{suffix}"),"provider":provider,"discovery":"direct",
            "player":{"kind":"embed","label":"Kodik","provider":"kodik","providerPlayerId":id},
            "translation":{"id":translation,"title":team,"type":kind,"language":"ru","team":team},
            "quality":text(&row["quality"],200).map(quality),"episode":episode,
            "access":{"url":url},"availability":availability,"sourceUrl":url
        }));
    }
    if !valid {
        return Err(ctx.invalid());
    }
    if options.is_empty() {
        return Ok(Value::Null);
    }
    let item = item.unwrap();
    let mut episode = options[0]["episode"].clone();
    let episodes = if episode.is_null() {
        Value::Null
    } else {
        episode["options"] = json!(options);
        json!([episode])
    };
    Ok(
        json!({"item":item,"episodes":episodes,"options":options,"sourceProviders":[{"provider":provider,"url":SOURCE,"ids":item["ids"]}]}),
    )
}

pub(super) async fn lookup<F: Future<Output = Result<Value, Error>>>(
    ctx: &Context<'_>,
    fetch: &impl Fn(StreamRequest) -> F,
) -> Result<Value, Error> {
    let q = ctx.query;
    let anime = q["type"] == "anime";
    let film = q["type"] == "movie" || (anime && q["animeKind"] == "movie");
    let episode = !q["episodeNumber"].is_null();
    let season = !q["seasonNumber"].is_null();
    let absolute = !q["absoluteEpisodeNumber"].is_null();
    if (film && episode) || episode != season || (anime && episode) != absolute {
        return Ok(Value::Null);
    }
    for key in ["shikimori", "kinopoisk", "imdb"] {
        if !anime && key == "shikimori" {
            continue;
        }
        let Some(id) = q["ids"][key].as_str().filter(|s| valid_id(key, s)) else {
            continue;
        };
        let mut url = Url::parse(SOURCE).unwrap();
        url.query_pairs_mut().extend_pairs([
            ("token", ctx.key),
            (&format!("{key}_id"), id),
            ("with_episodes", "true"),
            ("limit", "100"),
        ]);
        let payload = fetch(ctx.get_json(url)).await?;
        let rows = payload["results"].as_array().ok_or_else(|| ctx.invalid())?;
        if !rows.is_empty() {
            return map(ctx, rows);
        }
    }
    Ok(Value::Null)
}
