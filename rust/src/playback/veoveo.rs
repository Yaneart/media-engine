use super::*;
use embeds::{identity, scalar, text};
use std::collections::{BTreeMap, HashSet};

const BASE: &str = "https://api.rstprgapipt.com/balancer-api";
const API: &str = "https://api.rstprgapipt.com/balancer-api/proxy/playlists/catalog-api";

fn content_id(html: &str) -> Result<Option<&str>, ()> {
    let mut found = None;
    for (index, _) in html.match_indices("window.MOVIE_ID") {
        if html[..index].ends_with(|c: char| c.is_ascii_alphanumeric() || c == '_') {
            continue;
        }
        let Some(rest) = html[index + "window.MOVIE_ID".len()..]
            .trim_start()
            .strip_prefix('=')
        else {
            continue;
        };
        let Some((id, _)) = rest
            .trim_start()
            .lines()
            .next()
            .and_then(|l| l.split_once(';'))
        else {
            continue;
        };
        let id = id.trim();
        if !(1..=12).contains(&id.len())
            || id.starts_with('0')
            || !id.bytes().all(|c| c.is_ascii_digit())
            || found.is_some_and(|s| s != id)
        {
            return Err(());
        }
        found = Some(id);
    }
    Ok(found)
}

fn manifest(url: &str) -> Option<Url> {
    let url = Url::parse(&output_url(url)?).ok()?;
    (url.scheme() == "https" && url.path().to_ascii_lowercase().ends_with(".m3u8")).then_some(url)
}

// The host closes the body and reports the final URL and content type after redirects.
async fn probe<F: Future<Output = Result<Value, Error>>>(
    ctx: &Context<'_>,
    url: Url,
    fetch: &impl Fn(StreamRequest) -> F,
) -> Result<Option<Url>, Error> {
    for _ in 0..2 {
        let mut request = ctx.get_json(url.clone());
        request.response = StreamResponse::Manifest;
        request.headers.insert(
            "Accept".into(),
            "application/vnd.apple.mpegurl,application/x-mpegURL,*/*;q=0.8".into(),
        );
        let response = match fetch(request).await {
            Ok(v) => v,
            Err(Error::Cancelled) => return Err(Error::Cancelled),
            Err(_) => continue,
        };
        let mime = response["contentType"]
            .as_str()
            .unwrap_or("")
            .split(';')
            .next()
            .unwrap()
            .trim()
            .to_ascii_lowercase();
        if matches!(
            mime.as_str(),
            "application/vnd.apple.mpegurl"
                | "application/x-mpegurl"
                | "audio/mpegurl"
                | "audio/x-mpegurl"
        ) && let Some(resolved) = manifest(response["url"].as_str().unwrap_or(url.as_str()))
        {
            return Ok(Some(resolved));
        }
    }
    Ok(None)
}

#[derive(Default)]
struct Item<'a> {
    title: Option<&'a str>,
    variants: Vec<(&'a str, Option<&'a str>)>,
}

fn catalog(payload: &Value) -> Option<BTreeMap<(u32, u32), Item<'_>>> {
    let rows = payload.as_array()?;
    let mut items = BTreeMap::<_, Item>::new();
    let coordinate = |v: &Value| u32::try_from(v.as_u64()?).ok();
    for row in rows.iter().take(300) {
        let (Some(s), Some(e), Some(variants)) = (
            coordinate(&row["season"]["order"]),
            coordinate(&row["order"]),
            row["episodeVariants"].as_array(),
        ) else {
            continue;
        };
        let item = items.entry((s, e)).or_default();
        item.title = item.title.or_else(|| text(&row["title"]));
        item.variants.extend(
            variants
                .iter()
                .take(8)
                .filter_map(|v| Some((text(&v["filepath"])?, text(&v["title"])))),
        );
    }
    (rows.is_empty() || !items.is_empty()).then_some(items)
}

pub(super) async fn lookup<F: Future<Output = Result<Value, Error>>>(
    ctx: &Context<'_>,
    fetch: &impl Fn(StreamRequest) -> F,
) -> Result<Value, Error> {
    let q = ctx.query;
    let provider = ctx.provider;
    let embed = provider == "veoveo-embed";
    let anime = q["type"] == "anime";
    let movie = q["type"] == "movie" || anime && q["animeKind"] == "movie";
    let coords = ["seasonNumber", "episodeNumber", "absoluteEpisodeNumber"]
        .map(|k| q[k].as_u64().and_then(|n| u32::try_from(n).ok()));
    let [season, episode, absolute] = coords;
    if embed || movie {
        if coords.iter().any(Option::is_some) {
            return Ok(Value::Null);
        }
    } else if anime {
        if coords.iter().any(|n| n.unwrap_or(0) == 0)
            || ["shikimori", "myAnimeList", "aniList"]
                .iter()
                .all(|k| q["ids"][*k].is_null())
        {
            return Ok(Value::Null);
        }
    } else if absolute.is_some() || episode.is_some() && season.is_none() {
        return Ok(Value::Null);
    }
    let Some((source, id)) = identity(q, false) else {
        return Ok(Value::Null);
    };
    if ctx.key.is_empty() {
        return Err(ctx.error(FailureCode::ProviderUnauthorized));
    }
    let mut url = Url::parse(&format!("{BASE}/iframe")).unwrap();
    url.query_pairs_mut()
        .append_pair(if source == "kinopoisk" { "kp" } else { "imdb" }, id);
    let source_url = url.to_string();
    url.query_pairs_mut().append_pair("token", ctx.key);
    let mut request = ctx.get_json(url.clone());
    request.headers.insert("Accept".into(), "text/html".into());
    request.response = StreamResponse::Html;
    let html = fetch(request).await?;
    let Some(content) =
        content_id(html.as_str().ok_or_else(|| ctx.invalid())?).map_err(|_| ctx.invalid())?
    else {
        return Ok(Value::Null);
    };
    let details =
        fetch(ctx.get_json(Url::parse(&format!("{API}/contents/{content}")).unwrap())).await?;
    if scalar(&details["id"]).as_deref() != Some(content)
        || scalar(&details[format!("{source}Id")]).as_deref() != Some(id)
        || !embeds::matches_ids(q, &details, source, ["kinopoiskId", "imdbId", ""])
    {
        return Ok(Value::Null);
    }
    if embed {
        let kind = if movie {
            "Фильмы"
        } else {
            "Сериалы"
        };
        if details["contentType"]["name"] != kind {
            return Ok(Value::Null);
        }
        let player = embeds::Player {
            label: "VeoVeo",
            id: content,
            source,
            lookup: id,
        };
        return Ok(embeds::result(
            ctx,
            text(&details["title"]),
            vec![player.option(provider, url.as_str(), "0")],
            vec![],
        ));
    }
    let payload =
        fetch(ctx.get_json(Url::parse(&format!("{API}/episodes?content-id={content}")).unwrap()))
            .await?;
    let items = catalog(&payload).ok_or_else(|| ctx.invalid())?;
    let selected = if anime && !movie {
        let Some(pos) = verify_anime(q, &items.keys().copied().collect::<Vec<_>>()) else {
            return Ok(Value::Null);
        };
        Some(pos)
    } else {
        season.zip(episode)
    };
    let mut options = Vec::new();
    let mut episodes = Vec::new();
    let expires_at = expires(ctx.now_ms.saturating_add(300_000));
    for ((s, e), item) in items {
        if movie != (s == 0)
            || selected.is_some_and(|p| p != (s, e))
            || selected.is_none() && season.is_some_and(|n| n != s)
        {
            continue;
        }
        let pos = if anime {
            season.zip(episode).unwrap_or((s, e))
        } else {
            (s, e)
        };
        let position = (!movie).then(
            || json!({"seasonNumber":pos.0,"episodeNumber":pos.1,"absoluteEpisodeNumber":absolute}),
        );
        let mut seen = HashSet::new();
        let start = options.len();
        let mut next = 0;
        for (raw, title) in item.variants {
            let index = next;
            let url = if movie || selected.is_some() {
                let Some(url) = manifest(raw) else { continue };
                let Some(url) = probe(ctx, url, fetch).await? else {
                    continue;
                };
                next += 1;
                url
            } else {
                next += 1;
                let Some(url) = manifest(raw) else { continue };
                url
            };
            if !seen.insert(url.clone()) {
                continue;
            }
            let height = title
                .and_then(|t| {
                    t.split(|c: char| !c.is_ascii_digit())
                        .find(|s| (3..=4).contains(&s.len()))?
                        .parse::<u32>()
                        .ok()
                })
                .filter(|&h| h != 0);
            let translation = title.filter(|_| height.is_none()).unwrap_or("VeoVeo");
            let player_id = format!("{content}:{s}:{e}:{index}");
            options.push(json!({
                "id":format!("{provider}:{player_id}"),"provider":provider,
                "player":{"kind":"hls","label":"VeoVeo","providerPlayerId":player_id},
                "translation":{"title":translation,"type":"unknown","team":translation},
                "quality":{"label":height.map_or_else(||"Auto".into(),|h|format!("{h}p")),"height":height},
                "episode":position, "access":{"url":url.as_str()},"availability":"available",
                "expiresAt":expires_at,"sourceUrl":source_url
            }));
        }
        if !movie && options.len() > start {
            episodes.push(
                json!({"seasonNumber":pos.0,"episodeNumber":pos.1,"absoluteEpisodeNumber":absolute,
                "title":item.title,"options":options[start..]}),
            );
        }
    }
    Ok(embeds::result(ctx, None, options, episodes))
}
