use super::*;

pub(super) fn strip_null(v: &mut Value) {
    match v {
        Value::Object(o) => o.retain(|_, v| {
            strip_null(v);
            !v.is_null()
        }),
        Value::Array(a) => a.iter_mut().for_each(strip_null),
        _ => {}
    }
}
pub(super) fn expires(ms: i64) -> String {
    let t = time::OffsetDateTime::from_unix_timestamp_nanos(ms as i128 * 1_000_000)
        .unwrap_or(time::OffsetDateTime::UNIX_EPOCH);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        t.year(),
        t.month() as u8,
        t.day(),
        t.hour(),
        t.minute(),
        t.second(),
        t.millisecond()
    )
}

pub(super) fn output_url(raw: &str) -> Option<String> {
    if raw.bytes().any(|b| b.is_ascii_control()) {
        return None;
    }
    let url = Url::parse(raw).ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    let public = |ip: std::net::Ipv4Addr| {
        !matches!(
            ip.octets(),
            [0 | 10 | 127 | 224.., ..]
                | [100, 64..=127, ..]
                | [169, 254, ..]
                | [172, 16..=31, ..]
                | [192, 0, 0 | 2, _]
                | [192, 88, 99, _]
                | [192, 168, ..]
                | [198, 18 | 19, ..]
                | [198, 51, 100, _]
                | [203, 0, 113, _]
        )
    };
    let allowed = match url.host()? {
        url::Host::Domain(host) => {
            let h = host.trim_end_matches('.');
            h != "localhost" && !h.ends_with(".localhost")
        }
        url::Host::Ipv4(ip) => public(ip),
        url::Host::Ipv6(ip) => match ip.segments() {
            [0x64, 0xff9b, 0, 0, 0, 0, a, b] => public(((a as u32) << 16 | b as u32).into()),
            [0x2002, ..] | [0x2001, 0..=0x1ff | 0xdb8, ..] | [0x3ff0..=0x3fff, ..] => false,
            [0x2000..=0x3fff, ..] => true,
            _ => ip.to_ipv4().is_some_and(public),
        },
    };
    allowed.then(|| url.into())
}

fn positive(v: &Value) -> Option<u32> {
    u32::try_from(v.as_u64()?).ok().filter(|&n| n > 0)
}
pub(super) fn release_episode(q: &Value) -> Option<u32> {
    if !anime_coordinates(q) {
        return None;
    }
    validated_release(q)
}
pub(super) fn validated_release(q: &Value) -> Option<u32> {
    let r = &q["animeReleaseEpisode"];
    let counts = r["releaseEpisodeCounts"].as_array()?;
    let index = usize::try_from(r["releaseIndex"].as_u64()?).ok()?;
    let n = positive(&r["releaseEpisodeNumber"])?;
    if counts.len() > 100
        || counts.iter().any(|v| positive(v).is_none())
        || n > positive(counts.get(index)?)?
    {
        return None;
    }
    let absolute = counts[..index]
        .iter()
        .try_fold(n, |s, v| s.checked_add(positive(v)?))?;
    (absolute == positive(&q["absoluteEpisodeNumber"])?).then_some(n)
}
pub(super) fn verify_anime(q: &Value, catalog: &[(u32, u32)]) -> Option<(u32, u32)> {
    if !anime_coordinates(q) {
        return None;
    }
    let target = (
        positive(&q["seasonNumber"])?,
        positive(&q["episodeNumber"])?,
    );
    let absolute = positive(&q["absoluteEpisodeNumber"])? as usize;
    let r = &q["animeReleaseEpisode"];
    let release = if r.is_null() {
        None
    } else {
        Some(release_episode(q)?)
    };
    let mut rows: Vec<_> = catalog
        .iter()
        .copied()
        .filter(|&(s, e)| s > 0 && e > 0)
        .collect();
    rows.sort_unstable();
    rows.dedup();
    let mut prev = (1u32, 0u32);
    for (i, &row) in rows.iter().enumerate() {
        if !(row.0 == prev.0 && row.1 - 1 == prev.1
            || row.0 - 1 == prev.0 && row.1 == 1 && prev.1 != 0)
        {
            return None;
        }
        if row == target && i + 1 == absolute {
            return Some(target);
        }
        prev = row;
    }
    let local = release? as usize;
    let counts = r["releaseEpisodeCounts"].as_array()?;
    let mut sum = 0;
    let full = counts.iter().any(|n| {
        sum += n.as_u64().unwrap();
        sum == rows.len() as u64
    });
    let a = full.then(|| rows.get(absolute - 1)).flatten();
    let b = (counts[r["releaseIndex"].as_u64()? as usize] == rows.len())
        .then(|| rows.get(local - 1))
        .flatten();
    match (a, b) {
        (Some(x), Some(y)) if x != y => None,
        _ => a.or(b).copied(),
    }
}
fn anime_coordinates(q: &Value) -> bool {
    q["type"] == "anime"
        && q["animeKind"] != "movie"
        && positive(&q["seasonNumber"]).is_some()
        && positive(&q["episodeNumber"]).is_some()
        && ["aniList", "myAnimeList", "shikimori"]
            .iter()
            .any(|&k| q["ids"][k].as_str().is_some_and(|s| !s.is_empty()))
}
