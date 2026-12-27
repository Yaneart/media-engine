use super::*;
use std::collections::BTreeSet;

const SUMMARY: &str = "id,year,name,alias,is_blocked_by_geo,is_blocked_by_copyrights";
const EPISODES: &str = "episodes.id,episodes.name,episodes.ordinal,episodes.hls_480,episodes.hls_720,episodes.hls_1080";

pub(super) fn search_text(title: &str) -> String {
    title
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn field<'a>(v: &'a Value, key: &str, max: usize) -> Option<&'a str> {
    let s = v[key].as_str()?.trim();
    (!s.is_empty()).then(|| {
        &s[..s
            .char_indices()
            .nth(max)
            .map_or(s.len(), |(index, _)| index)]
    })
}

fn summary_id(row: &Value) -> Option<u64> {
    let name = &row["name"];
    if !matches!(row["year"].as_u64(), Some(1800..=3000))
        || ["main", "english", "alternative"]
            .iter()
            .any(|k| !name[*k].is_null() && !name[*k].is_string())
        || (!row["alias"].is_null() && !row["alias"].is_string())
        || ["is_blocked_by_geo", "is_blocked_by_copyrights"]
            .iter()
            .any(|k| !row[*k].is_null() && !row[*k].is_boolean())
    {
        return None;
    }
    field(name, "main", 500).or_else(|| field(name, "english", 500))?;
    row["id"]
        .as_u64()
        .filter(|n| (1..=9007199254740991).contains(n))
}

fn matches(row: &Value, title: &str, year: &Value) -> bool {
    let name = &row["name"];
    let aliases = field(name, "alternative", 2000)
        .unwrap_or_default()
        .split([',', ';', '|'])
        .filter(|s| !s.trim().is_empty())
        .take(16);
    row["year"] == *year
        && !title.is_empty()
        && ["main", "english"]
            .iter()
            .filter_map(|k| field(name, k, 500))
            .chain(aliases)
            .any(|s| search_text(s) == title)
}

fn episode_id(row: &Value) -> Option<&str> {
    if !(0.0..=100_000.).contains(&row["ordinal"].as_f64()?)
        || ["name", "hls_480", "hls_720", "hls_1080"]
            .iter()
            .any(|k| !row[*k].is_null() && !row[*k].is_string())
    {
        return None;
    }
    field(row, "id", 200)
}

pub(super) async fn lookup<F: Future<Output = Result<Value, Error>>>(
    ctx: &Context<'_>,
    fetch: &impl Fn(StreamRequest) -> F,
) -> Result<Value, Error> {
    let q = ctx.query;
    if q["type"] != "anime" || !q["year"].is_u64() {
        return Ok(Value::Null);
    }
    let local = release_episode(q);
    if local.is_none() && (!q["seasonNumber"].is_null() || !q["episodeNumber"].is_null()) {
        return Ok(Value::Null);
    }
    let original = q["title"].as_str().filter(|_| ctx.titles.is_none());
    for title in original
        .into_iter()
        .chain(ctx.titles.unwrap_or_default().iter().map(String::as_str))
        .filter(|s| !s.trim().is_empty())
    {
        let result = find(ctx, fetch, title, local).await?;
        if !result.is_null() {
            return Ok(result);
        }
    }
    Ok(Value::Null)
}

async fn find<F: Future<Output = Result<Value, Error>>>(
    ctx: &Context<'_>,
    fetch: &impl Fn(StreamRequest) -> F,
    title: &str,
    local: Option<u32>,
) -> Result<Value, Error> {
    let q = ctx.query;
    let mut url = Url::parse("https://aniliberty.top/api/v1/app/search/releases").unwrap();
    url.query_pairs_mut()
        .extend_pairs([("query", title), ("include", SUMMARY)]);
    let response = fetch(ctx.get_json(url)).await?;
    let rows = response.as_array().ok_or_else(|| ctx.invalid())?;
    let valid = rows
        .iter()
        .take(50)
        .filter_map(|row| Some((row, summary_id(row)?)))
        .collect::<Vec<_>>();
    if !rows.is_empty() && valid.is_empty() {
        return Err(ctx.invalid());
    }
    let normalized = search_text(title);
    let ids = valid
        .into_iter()
        .filter(|(row, _)| matches(row, &normalized, &q["year"]))
        .map(|(_, id)| id)
        .collect::<BTreeSet<_>>();
    if ids.len() != 1 {
        return Ok(Value::Null);
    }
    let id = ids.first().unwrap();
    let source = format!("https://aniliberty.top/api/v1/anime/releases/{id}");
    let mut url = Url::parse(&source).unwrap();
    url.query_pairs_mut()
        .append_pair("include", &format!("{SUMMARY},{EPISODES}"));
    let mut request = ctx.get_json(url);
    request.optional_404 = true;
    let row = fetch(request).await?;
    if row.is_null() {
        return Ok(Value::Null);
    }
    let release_id = summary_id(&row).ok_or_else(|| ctx.invalid())?;
    let rows = row["episodes"].as_array().ok_or_else(|| ctx.invalid())?;
    let mut seen = BTreeSet::new();
    let requested = local
        .map(f64::from)
        .or_else(|| q["absoluteEpisodeNumber"].as_f64());
    let selected = rows
        .iter()
        .take(200)
        .filter_map(|ep| {
            let id = episode_id(ep)?;
            (seen.insert(id) && requested.is_none_or(|n| ep["ordinal"].as_f64() == Some(n)))
                .then_some((ep, id))
        })
        .collect::<Vec<_>>();
    if !rows.is_empty() && seen.is_empty() {
        return Err(ctx.invalid());
    }
    if release_id != *id
        || !matches(&row, &normalized, &q["year"])
        || (requested.is_some() && selected.len() != 1)
    {
        return Ok(Value::Null);
    }
    let availability = if row["is_blocked_by_geo"] == true {
        "region_locked"
    } else if row["is_blocked_by_copyrights"] == true {
        "temporarily_unavailable"
    } else {
        "available"
    };
    let provider = ctx.provider;
    let mut episodes = Vec::new();
    let mut options = Vec::new();
    for (ep, key) in selected {
        let mut episode = if local.is_some() {
            json!({"seasonNumber":q["seasonNumber"],"episodeNumber":q["episodeNumber"],"absoluteEpisodeNumber":q["absoluteEpisodeNumber"]})
        } else {
            json!({"absoluteEpisodeNumber":ep["ordinal"]})
        };
        let start = options.len();
        for height in [1080, 720, 480] {
            let Some(url) = field(ep, &format!("hls_{height}"), 8192).and_then(output_url) else {
                continue;
            };
            options.push(json!({
                "id":format!("{provider}:{id}:{key}:{height}"),"provider":provider,
                "player":{"kind":"hls","label":"AniLiberty","providerPlayerId":key},
                "translation":{"title":"AniLiberty","team":"AniLiberty","type":"voiceover","language":"ru"},
                "quality":{"label":format!("{height}p"),"height":height},
                "episode":episode,"access":{"url":url},"availability":availability,"sourceUrl":source
            }));
        }
        if start < options.len() {
            episode["title"] = json!(field(ep, "name", 500));
            episode["options"] = json!(&options[start..]);
            episodes.push(episode);
        }
    }
    if options.is_empty() {
        return Ok(Value::Null);
    }
    Ok(
        json!({"item":{"type":"anime","title":title,"year":q["year"]},"episodes":episodes,"options":options,"sourceProviders":[{"provider":provider,"url":source}]}),
    )
}
