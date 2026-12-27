use super::*;
use std::collections::{BTreeMap, HashSet};

const PROVIDER: &str = "filmix-streaming";

struct Post {
    id: u64,
    title: String,
    original: Option<String>,
    year: u64,
    section: u64,
    slug: Option<String>,
}

fn string(value: &Value, max: usize) -> Option<String> {
    let raw = value.as_str()?.trim();
    (!raw.is_empty()).then(|| raw.chars().take(max).collect())
}

impl Post {
    fn parse(row: &Value) -> Option<Self> {
        for key in ["original_title", "alt_name"] {
            if !row[key].is_null() && !row[key].is_string() {
                return None;
            }
        }
        Some(Self {
            id: row["id"]
                .as_u64()
                .filter(|v| (1..=9_007_199_254_740_991).contains(v))?,
            title: string(&row["title"], 500)?,
            original: string(&row["original_title"], 500),
            year: row["year"].as_u64().filter(|v| (1800..=3000).contains(v))?,
            section: row["section"].as_u64().filter(|&v| v <= 10000)?,
            slug: string(&row["alt_name"], 500),
        })
    }

    fn titles(&self) -> impl Iterator<Item = String> {
        std::iter::once(&self.title)
            .chain(&self.original)
            .map(|s| aniliberty::search_text(s))
            .filter(|s| !s.is_empty())
    }

    fn source(&self) -> Option<Url> {
        let slug = self.slug.as_ref()?;
        if slug.chars().count() > 300
            || !slug
                .chars()
                .all(|c| c.is_alphanumeric() || c == '_' || c == '-')
        {
            return None;
        }
        let category = if self.section == 7 { "seria" } else { "film" };
        Url::parse(&format!(
            "https://filmix.my/{category}/{}-{slug}.html",
            self.id
        ))
        .ok()
    }
}

struct Track {
    translation: String,
    link: String,
    heights: Vec<u64>,
}

fn template(link: &str) -> Option<&str> {
    let path = link.split(['?', '#']).next()?.strip_suffix(".mp4")?;
    let (_, field) = path.rsplit_once('_')?;
    if field == "%s" {
        return Some(field);
    }
    let numbers = field.strip_prefix('[')?.strip_suffix(']')?;
    (!numbers.is_empty() && numbers.bytes().all(|b| b.is_ascii_digit() || b == b','))
        .then_some(field)
}

impl Track {
    fn parse(row: &Value, fallback: Option<&str>) -> Option<Self> {
        if !row["translation"].is_null() && !row["translation"].is_string() {
            return None;
        }
        let translation =
            string(&row["translation"], 500).or_else(|| fallback.map(str::to_owned))?;
        let link = string(&row["link"], 8192)?;
        let heights = if row["qualities"].is_null() {
            template(&link)
                .unwrap_or_default()
                .trim_matches(['[', ']'])
                .split(',')
                .filter_map(|q| q.parse().ok())
                .collect()
        } else {
            let values = row["qualities"].as_array()?;
            let parsed: Vec<_> = values
                .iter()
                .filter_map(Value::as_u64)
                .filter(|v| (1..=10000).contains(v))
                .collect();
            if !values.is_empty() && parsed.is_empty() {
                return None;
            }
            parsed
        };
        Some(Self {
            translation,
            link,
            heights,
        })
    }
}

fn number(key: &str) -> Option<u64> {
    if !key.bytes().all(|b| b.is_ascii_digit()) || key.starts_with('0') {
        return None;
    }
    key.parse().ok().filter(|&n| n <= 100000)
}

// Numeric JSON keys enumerate in numeric order in the provider's JS client.
fn numbered(v: &Value, limit: usize) -> Vec<(u64, &Value)> {
    if let Some(rows) = v.as_array() {
        return rows
            .iter()
            .take(limit)
            .enumerate()
            .map(|(i, row)| (i as u64 + 1, row))
            .collect();
    }
    let mut rows: Vec<_> = v
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(k, v)| Some((number(k)?, v)))
        .collect();
    rows.sort_unstable_by_key(|(n, _)| *n);
    rows.truncate(limit);
    rows
}

fn tracks(links: &Value, episode: Option<(u64, u64)>) -> Option<Vec<(usize, Track)>> {
    if !links.is_object() {
        return None;
    }
    let mut tracks = Vec::new();
    let Some((season, episode)) = episode else {
        let Some(movie) = links.get("movie") else {
            return Some(tracks);
        };
        let rows = movie.as_array()?;
        tracks.extend(
            rows.iter()
                .take(50)
                .filter_map(|row| Track::parse(row, None))
                .enumerate(),
        );
        return (rows.is_empty() || !tracks.is_empty()).then_some(tracks);
    };
    let Some(playlist) = links.get("playlist") else {
        return Some(tracks);
    };
    let mut valid = playlist.as_object()?.is_empty();
    for (n, season_data) in numbered(playlist, 100) {
        let mut index = 0;
        for (name, entries) in season_data.as_object().into_iter().flatten().take(50) {
            let name: String = name.trim().chars().take(500).collect();
            if name.is_empty() {
                continue;
            }
            let mut present = false;
            for (e, row) in numbered(entries, 500) {
                if let Some(track) = Track::parse(row, Some(&name)) {
                    valid = true;
                    present = true;
                    if n == season && e == episode {
                        tracks.push((index, track));
                        break;
                    }
                    if n != season {
                        break;
                    }
                }
            }
            index += usize::from(present);
        }
    }
    valid.then_some(tracks)
}

fn request(ctx: &Context<'_>, path: &str) -> Result<StreamRequest, Error> {
    let device = ctx.filmix_device;
    if device.len() != 16
        || !device.bytes().all(|b| b.is_ascii_hexdigit())
        || ctx.key.is_empty()
        || ctx.key.len() > 512
        || ctx.key.contains(char::is_whitespace)
    {
        return Err(Error::InvalidQuery);
    }
    let mut url = Url::parse(ctx.filmix_base.unwrap_or("http://filmixapp.cyou/api/v2"))
        .map_err(|_| Error::InvalidQuery)?;
    if !matches!(url.scheme(), "https" | "http")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(Error::InvalidQuery);
    }
    url.set_query(None);
    url.set_fragment(None);
    url.set_path(&format!("{}/{path}", url.path().trim_end_matches('/')));
    url.query_pairs_mut().extend_pairs([
        ("app_lang", "ru_RU"),
        ("user_dev_id", &device.to_ascii_lowercase()),
        ("user_dev_name", "media-engine"),
        ("user_dev_vendor", "media-engine"),
        ("user_dev_os", "node"),
        ("user_dev_apk", "2.2.13"),
        ("user_dev_token", ctx.key),
    ]);
    if path == "search" {
        url.query_pairs_mut().append_pair(
            "story",
            ctx.query["title"].as_str().ok_or(Error::InvalidQuery)?,
        );
    }
    let mut request = ctx.get_json(url);
    request.optional_404 = path != "search";
    Ok(request)
}

pub(super) async fn lookup<F: Future<Output = Result<Value, Error>>>(
    ctx: &Context<'_>,
    fetch: &impl Fn(StreamRequest) -> F,
) -> Result<Value, Error> {
    let q = ctx.query;
    let (Some(title), Some(year)) = (q["title"].as_str(), q["year"].as_u64()) else {
        return Ok(Value::Null);
    };
    if title.trim().is_empty() || !q["absoluteEpisodeNumber"].is_null() {
        return Ok(Value::Null);
    }
    let episode = match (
        q["type"].as_str(),
        q["seasonNumber"].as_u64(),
        q["episodeNumber"].as_u64(),
    ) {
        (Some("movie"), None, None) => None,
        (Some("series"), Some(s), Some(e)) => Some((s, e)),
        _ => return Ok(Value::Null),
    };
    let response = fetch(request(ctx, "search")?).await?;
    let rows = response.as_array().ok_or_else(|| ctx.invalid())?;
    let candidates: Vec<_> = rows.iter().take(50).filter_map(Post::parse).collect();
    if !rows.is_empty() && candidates.is_empty() {
        return Err(ctx.invalid());
    }
    let matching: BTreeMap<_, _> = candidates
        .into_iter()
        .filter(|post| post.year == year && (post.section == 7) == episode.is_some())
        .map(|p| (p.id, p))
        .collect();
    let needle = aniliberty::search_text(title);
    if needle.is_empty() {
        return Ok(Value::Null);
    }
    let mut exact = matching
        .values()
        .filter(|p| p.titles().any(|t| t == needle));
    let Some(candidate) = exact
        .next()
        .or_else(|| matching.values().next().filter(|_| matching.len() == 1))
    else {
        return Ok(Value::Null);
    };
    if exact.next().is_some() {
        return Ok(Value::Null);
    }
    let row = fetch(request(ctx, &format!("post/{}", candidate.id))?).await?;
    if row.is_null() {
        return Ok(Value::Null);
    }
    let post = Post::parse(&row).ok_or_else(|| ctx.invalid())?;
    if post.id != candidate.id
        || post.year != year
        || post.section != candidate.section
        || !post
            .titles()
            .any(|t| candidate.titles().any(|other| other == t))
    {
        return Ok(Value::Null);
    }
    let tracks = tracks(&row["player_links"], episode).ok_or_else(|| ctx.invalid())?;
    let source = candidate.source().map(String::from);
    let suffix = episode
        .map(|(s, e)| format!(":{s}:{e}"))
        .unwrap_or_default();
    let coords = episode.map(|(s, e)| json!({"seasonNumber":s,"episodeNumber":e}));
    let expiry = expires(ctx.now_ms.saturating_add(900_000));
    let mut seen = HashSet::new();
    let mut options = Vec::new();
    for (index, track) in tracks {
        let Some(field) = template(&track.link) else {
            continue;
        };
        if matches!(
            track
                .translation
                .split_whitespace()
                .next()
                .unwrap_or_default()
                .to_lowercase()
                .as_str(),
            "заблокировано" | "недоступно"
        ) {
            continue;
        }
        let player = format!("{}{suffix}:{index}", post.id);
        for height in [720, 480] {
            if !track.heights.contains(&height) {
                continue;
            }
            let Some(url) = output_url(&track.link.replacen(
                &format!("_{field}.mp4"),
                &format!("_{height}.mp4"),
                1,
            )) else {
                continue;
            };
            let Ok(parsed) = Url::parse(&url) else {
                continue;
            };
            let path = parsed.path().to_ascii_lowercase();
            if !path.ends_with(".mp4")
                || path.ends_with(&format!("/abuse_{height}.mp4"))
                || !seen.insert((track.translation.clone(), url.clone()))
            {
                continue;
            }
            options.push(json!({
                "id":format!("{PROVIDER}:{player}:{height}"),"provider":PROVIDER,
                "player":{"kind":"mp4","label":"Filmix","providerPlayerId":player},
                "translation":{"title":track.translation,"type":"unknown"},
                "quality":{"label":format!("{height}p"),"height":height},
                "episode":coords,"access":{"url":url},"availability":"available","expiresAt":expiry,"sourceUrl":source
            }));
        }
    }
    if options.is_empty() {
        return Ok(Value::Null);
    }
    Ok(json!({
        "item":{"type":q["type"],"title":post.title,"originalTitle":post.original,"year":year},
        "episodes":episode.map(|(s,e)|[json!({"seasonNumber":s,"episodeNumber":e,"options":options})]),
        "options":options,"sourceProviders":[{"provider":PROVIDER,"url":source}]
    }))
}
