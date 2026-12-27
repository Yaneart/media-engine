use super::*;
use std::{collections::HashSet, future::poll_fn, task::Poll};

const API: &str = "https://plapi.cdnvideohub.com/api/v1/player/sv";
const PROVIDER: &str = "videohub-streaming";
// Upstream names are reversed for 4K and 2K.
const QUALITIES: [(&str, &str, u32); 9] = [
    ("mpeg2kUrl", "4K", 2160),
    ("mpeg4kUrl", "2K", 1440),
    ("mpegQhdUrl", "1440p", 1440),
    ("mpegFullHdUrl", "1080p", 1080),
    ("mpegHighUrl", "720p", 720),
    ("mpegMediumUrl", "480p", 480),
    ("mpegLowUrl", "360p", 360),
    ("mpegLowestUrl", "240p", 240),
    ("mpegTinyUrl", "144p", 144),
];

fn text(v: &Value, max: usize) -> Option<&str> {
    v.as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.encode_utf16().count() <= max)
}

#[derive(Clone)]
struct Entry {
    id: String,
    coords: Option<(u32, u32)>,
    translation: Value,
}

fn entry(row: &Value, serial: bool) -> Option<Entry> {
    let id = if let Some(n) = row["vkId"]
        .as_u64()
        .filter(|n| (1..=9_007_199_254_740_991).contains(n))
    {
        n.to_string()
    } else {
        text(&row["vkId"], 20)
            .filter(|s| !s.starts_with('0') && s.bytes().all(|b| b.is_ascii_digit()))?
            .into()
    };
    let coords = if serial {
        Some((
            row["season"].as_u64()?.try_into().ok()?,
            row["episode"]
                .as_u64()
                .filter(|&n| n > 0)?
                .try_into()
                .ok()?,
        ))
    } else {
        None
    };
    let studio = text(&row["voiceStudio"], 200);
    let kind = text(&row["voiceType"], 200);
    let title = studio.or(kind).unwrap_or("VideoHUB");
    let label = kind.unwrap_or(title).to_lowercase();
    let category = [
        ("субтит", "subtitles"),
        ("дубляж", "dub"),
        ("голос", "voiceover"),
        ("оригинал", "original"),
    ]
    .into_iter()
    .find_map(|(part, category)| label.contains(part).then_some(category))
    .unwrap_or("unknown");
    Some(Entry {
        id,
        coords,
        translation: json!({"title":title,"type":category,"team":studio}),
    })
}

struct Selection<'a> {
    id: &'a str,
    ua: &'a str,
    episode: Option<Value>,
    suffix: String,
}

impl Selection<'_> {
    fn options(
        &self,
        item: &Entry,
        source: &str,
        video: &Value,
        expiry: i64,
    ) -> Option<Vec<Value>> {
        let sources = video["sources"].as_object()?;
        let mut urls = HashSet::new();
        let mut options = Vec::new();
        for (key, label, height) in QUALITIES {
            let Some(url) = sources
                .get(key)
                .and_then(Value::as_str)
                .and_then(|s| output_url(s.trim()))
            else {
                continue;
            };
            if !url.starts_with("https://") || !urls.insert(url.clone()) {
                continue;
            }
            options.push(json!({
                "id": format!("{PROVIDER}:{}{}:{}:{label}",self.id,self.suffix,item.id),
                "provider": PROVIDER,
                "player": {"kind":"mp4","label":"VideoHUB","providerPlayerId":format!("{}{}",item.id,self.suffix)},
                "translation": item.translation,
                "quality": {"label":label,"height":height},
                "episode": self.episode,
                "access": {"url":url,"headers":{"User-Agent":self.ua}},
                "availability": "available",
                "expiresAt": expires(expiry),
                "sourceUrl": source
            }));
        }
        Some(options)
    }
}

pub(super) async fn lookup<F: Future<Output = Result<Value, Error>>>(
    ctx: &Context<'_>,
    fetch: &impl Fn(StreamRequest) -> F,
) -> Result<Value, Error> {
    let q = ctx.query;
    let Some(id) = q["ids"]["kinopoisk"].as_str().filter(|s| {
        (1..=12).contains(&s.len()) && !s.starts_with('0') && s.bytes().all(|b| b.is_ascii_digit())
    }) else {
        return Ok(Value::Null);
    };
    let anime = q["type"] == "anime";
    let movie = q["type"] == "movie" || (anime && q["animeKind"] == "movie");
    let (episode, suffix) = if movie {
        if ["seasonNumber", "episodeNumber", "absoluteEpisodeNumber"]
            .iter()
            .any(|&key| !q[key].is_null())
        {
            return Ok(Value::Null);
        }
        (None, String::new())
    } else {
        let (Some(s), Some(e)) = (
            q["seasonNumber"].as_u64(),
            q["episodeNumber"].as_u64().filter(|&n| n > 0),
        ) else {
            return Ok(Value::Null);
        };
        let absolute = &q["absoluteEpisodeNumber"];
        let key = if anime {
            if s == 0
                || absolute.as_u64().is_none_or(|n| n == 0)
                || !["aniList", "myAnimeList", "shikimori"]
                    .iter()
                    .any(|&k| q["ids"][k].is_string())
            {
                return Ok(Value::Null);
            }
            format!(":a:{absolute}:s:{s}:e:{e}")
        } else if absolute.is_null() {
            format!(":{s}:{e}")
        } else {
            return Ok(Value::Null);
        };
        (
            Some(json!({"seasonNumber":s,"episodeNumber":e,"absoluteEpisodeNumber":absolute})),
            key,
        )
    };
    let ua = ctx.user_agent.trim();
    let ua = if ua.is_empty()
        || ua.encode_utf16().count() > 512
        || ua.bytes().any(|b| b.is_ascii_control())
    {
        "MediaEngine/2.0.1 (https://github.com/Yaneart/media-engine)"
    } else {
        ua
    };
    let request = |url: &str| {
        let mut req = ctx.get_json(Url::parse(url).unwrap());
        req.headers.insert("User-Agent".into(), ua.into());
        req
    };
    let url = format!("{API}/playlist?pub=12&aggr=kp&id={id}");
    let key = format!("{url}\0{ua}");
    let (serial, entries, name): (bool, Vec<Entry>, Option<String>) =
        if let Some((hit, _)) = ctx.video.and_then(|c| c.read(&key)) {
            hit
        } else {
            let data = fetch(request(&url)).await?;
            let serial = data["isSerial"].as_bool().ok_or_else(|| ctx.invalid())?;
            let rows = data["items"].as_array().ok_or_else(|| ctx.invalid())?;
            let entries: Vec<_> = rows
                .iter()
                .take(1000)
                .filter_map(|row| entry(row, serial))
                .collect();
            if !rows.is_empty() && entries.is_empty() {
                return Err(ctx.invalid());
            }
            let playlist = (
                serial,
                entries,
                text(&data["titleName"], 500).map(str::to_owned),
            );
            if let Some(cache) = ctx.video {
                cache.write(
                    key,
                    playlist.clone(),
                    std::time::Duration::from_secs(300),
                    std::time::Duration::ZERO,
                )
            }
            playlist
        };
    if serial == movie {
        return Ok(Value::Null);
    }
    let target = if movie {
        None
    } else if anime {
        let catalog: Vec<_> = entries.iter().filter_map(|row| row.coords).collect();
        let Some(coords) = verify_anime(q, &catalog) else {
            return Ok(Value::Null);
        };
        Some(coords)
    } else {
        let coords = |key: &str| q[key].as_u64().and_then(|v| u32::try_from(v).ok());
        let Some(coords) = coords("seasonNumber").zip(coords("episodeNumber")) else {
            return Ok(Value::Null);
        };
        Some(coords)
    };
    let title = name.as_deref().or_else(|| q["title"].as_str());
    let selection = Selection {
        id,
        ua,
        episode,
        suffix,
    };
    let mut selected = entries
        .iter()
        .filter(|row| row.coords == target)
        .take(8)
        .enumerate();
    let mut resolved = vec![Vec::new(); 8];
    let mut running = Vec::new();
    let mut error = None;
    let mut result = Value::Null;
    // Resolve up to four lookups at once. Publish by completion, retain playlist order.
    loop {
        while running.len() < 4 {
            let Some((index, item)) = selected.next() else {
                break;
            };
            let source = format!("{API}/video/{}", item.id);
            let key = format!("{source}\0{ua}");
            let req = request(&source);
            let task = Box::pin(async move {
                if let Some(((video, expiry), _)) =
                    ctx.video.and_then(|c| c.read::<(Value, i64)>(&key))
                    // Allow the entire longest provider budget (queue included) plus
                    // the one-second link margin before emitting the final frame.
                    && expiry > ctx.now_ms.saturating_add(21_000)
                {
                    return Ok((video, expiry, None));
                }
                let video = fetch(req).await?;
                Ok((video, ctx.now_ms.saturating_add(300000), Some(key)))
            });
            running.push((index, item, source, task));
        }
        if running.is_empty() {
            break;
        }
        let (position, response) = poll_fn(|cx| {
            for (i, (_, _, _, task)) in running.iter_mut().enumerate() {
                if let Poll::Ready(value) = task.as_mut().poll(cx) {
                    return Poll::Ready((i, value));
                }
            }
            Poll::Pending
        })
        .await;
        let (index, item, source, _) = running.remove(position);
        match response.and_then(|(video, expiry, key)| {
            let options = selection
                .options(item, &source, &video, expiry)
                .ok_or_else(|| ctx.invalid())?;
            if let (Some(cache), Some(key)) = (ctx.video, key)
                && !options.is_empty()
            {
                let mut sources = serde_json::Map::new();
                for (field, _, _) in QUALITIES {
                    if let Some(s) = video["sources"][field].as_str() {
                        sources.insert(field.into(), json!(s));
                    }
                }
                cache.write(
                    key,
                    (json!({"sources":sources}), expiry),
                    std::time::Duration::from_secs(299),
                    std::time::Duration::ZERO,
                );
            }
            Ok(options)
        }) {
            Err(Error::Cancelled) => return Err(Error::Cancelled),
            Err(e) => {
                error.get_or_insert(e);
                continue;
            }
            Ok(options) if options.is_empty() => continue,
            Ok(options) => resolved[index] = options,
        }
        let mut seen = HashSet::new();
        let options: Vec<_> = resolved
            .iter()
            .flatten()
            .filter(|opt| {
                seen.insert((
                    opt["translation"]["title"].as_str(),
                    opt["quality"]["label"].as_str(),
                    opt["access"]["url"].as_str(),
                ))
            })
            .collect();
        let episodes = selection.episode.clone().map(|mut e| {
            e["options"] = json!(options);
            [e]
        });
        result = json!({"item":{"type":q["type"],"title":title,"year":q["year"],"ids":q["ids"]},
            "options":options,"episodes":episodes,"sourceProviders":[{"provider":PROVIDER,"url":url,"ids":q["ids"]}]});
        strip_null(&mut result);
        (ctx.partial)(result.clone());
    }
    if result.is_null()
        && let Some(e) = error
    {
        return Err(e);
    }
    Ok(result)
}

#[cfg(test)]
#[tokio::test]
async fn first_usable_source_can_finish_before_the_first_playlist_entry() {
    use std::sync::Mutex;
    let partials = Mutex::new(Vec::new());
    let ctx = Context {
        provider: PROVIDER,
        query: &json!({"type":"movie","ids":{"kinopoisk":"200"}}),
        key: "",
        user_agent: "Test/1",
        filmix_base: None,
        filmix_device: "",
        titles: None,
        video: None,
        now_ms: 0,
        partial: &|v| partials.lock().unwrap().push(v),
    };
    let result = lookup(&ctx, &|request| async move {
        assert_eq!(request.headers["User-Agent"], "Test/1");
        let id = request.url.path().rsplit('/').next().unwrap();
        if id == "playlist" {
            return Ok(json!({"isSerial":false,"items":[{"vkId":1},{"vkId":2}]}));
        }
        if id == "1" {
            tokio::task::yield_now().await;
        }
        Ok(json!({"sources":{"mpegHighUrl":format!("https://cdn.test/{id}.mp4")}}))
    })
    .await
    .unwrap();
    let partials = partials.into_inner().unwrap();
    assert_eq!(partials.len(), 2);
    assert_eq!(
        partials[0]["options"][0]["access"]["url"],
        "https://cdn.test/2.mp4"
    );
    assert_eq!(
        result["options"][0]["access"]["url"],
        "https://cdn.test/1.mp4"
    );
    assert_eq!(result, partials[1]);
}
