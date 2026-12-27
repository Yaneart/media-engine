use super::*;
fn one_edit(a: &[char], b: &[char]) -> bool {
    let i = a.iter().zip(b).take_while(|(l, r)| l == r).count();
    if i == a.len().min(b.len()) {
        return a.len().abs_diff(b.len()) <= 1;
    }
    if a.len() == b.len() {
        a[i + 1..] == b[i + 1..]
    } else if a.len() > b.len() {
        a[i + 1..] == b[i..]
    } else {
        a[i..] == b[i + 1..]
    }
}
fn similarity(left: &str, right: &str) -> f64 {
    if left == right {
        return 1.;
    }
    let a: Vec<_> = left.chars().collect();
    let mut b: Vec<_> = right.chars().collect();
    let len = a.len().max(b.len()) as f64;
    let min = a.len().min(b.len());
    if min < 4 || a.len().abs_diff(b.len()) > 2 {
        return 0.;
    }
    if one_edit(&a, &b) || b.ends_with(&['s']) && one_edit(&a, &b[..b.len() - 1]) {
        return 1. - 1. / len;
    }
    for i in 1..b.len() {
        b.swap(i - 1, i);
        if a == b {
            return 1. - 1. / len;
        }
        if min >= 6 && one_edit(&a, &b) {
            return 1. - 2. / len;
        }
        b.swap(i - 1, i)
    }
    0.
}
fn relevance(title: &str, query: &str) -> f64 {
    if query.is_empty() || title.is_empty() {
        return 0.;
    }
    if title == query {
        return 1.;
    }
    if title.replace(' ', "") == query.replace(' ', "") {
        return 0.98;
    }
    let words: Vec<_> = query.split_whitespace().collect();
    let n = words.len();
    let m = title.split_whitespace().count();
    let scale = if n < 2 {
        1.
    } else {
        0.5 + 0.5 * n.min(m) as f64 / n.max(m) as f64
    };
    if title.starts_with(&format!("{query} ")) {
        return scale * 0.92;
    }
    if format!(" {title} ").contains(&format!(" {query} ")) {
        return scale * 0.75;
    }
    if words.iter().all(|w| title.contains(w)) {
        return scale * 0.55;
    }
    let mut total = 0.;
    for w in words {
        let best = title
            .split_whitespace()
            .map(|s| similarity(w, s))
            .fold(0., f64::max);
        if best < if n >= 3 { 0.7 } else { 0.75 } {
            return 0.;
        }
        total += best;
    }
    scale * 0.7 * total / n as f64
}
struct Ranked {
    data: Metadata,
    score: f64,
    relevance: f64,
    family: String,
    local: u8,
    priority: usize,
}
fn score(group: Merged<'_>, q: &str, rows: &[Row], candidates: &[Candidate]) -> Ranked {
    let mut confidence: f64 = 0.;
    let mut exact = false;
    let mut family = String::new();
    let mut best = 0.;
    for c in &group.members {
        let i = candidates.iter().position(|v| std::ptr::eq(v, *c)).unwrap();
        confidence = confidence.max(rows[i].confidence);
        exact |= std::iter::once(&c.title)
            .chain(&c.original_title)
            .any(|t| normalize_title(t) == q);
        for title in c.titles() {
            let title = normalize_title(title);
            let r = relevance(&title, q);
            if r > best {
                best = r;
                family = title
            }
        }
    }
    let shared = group.members.iter().enumerate().any(|(i, a)| {
        group.members[..i].iter().any(|b| {
            [Imdb, Tmdb, Kinopoisk, Shikimori, MyAnimeList]
                .iter()
                .any(|k| a.ids.contains_key(k) && a.ids.get(k) == b.ids.get(k))
        })
    });
    let same = group
        .members
        .iter()
        .skip(1)
        .any(|c| c.title == group.members[0].title);
    let data = assemble(group, rows, candidates);
    let f = &data.fields;
    let c = &data.item;
    let multi = data.sources.len() > 1;
    let mut local = 0;
    let score = if q.is_empty() {
        let ru = |s: &str| s.chars().any(|c| matches!(c,'а'..='я'|'А'..='Я'|'ё'|'Ё'));
        local = ru(&c.title) as u8
            + ru(f.description.as_deref().unwrap_or("")) as u8
            + f.genres.iter().any(|s| ru(s)) as u8;
        if shared {
            1.
        } else if same {
            0.9
        } else if multi {
            0.8
        } else {
            confidence
        }
    } else {
        let base = if shared {
            0.44 + 0.18 * confidence
        } else if same {
            0.62
        } else if multi {
            0.52
        } else {
            confidence * 0.45
        };
        let votes = f.ratings.iter().filter_map(|r| r.votes).max().unwrap_or(0);
        let popularity = (((votes as f64 + 1.).log10() - 3.) / 4.).clamp(0., 1.);
        let rating = f
            .ratings
            .iter()
            .map(|r| {
                r.value / r.max
                    * match r.votes {
                        None => 0.2,
                        Some(0..1000) => 0.3,
                        Some(1000..100000) => 0.6,
                        _ => 1.,
                    }
            })
            .fold(0., f64::max);
        let has = |k| c.ids.contains_key(&k);
        let anime = has(Shikimori) || has(MyAnimeList) || has(AniList);
        let ids = if has(Imdb) || anime && votes >= 100000 {
            1.
        } else if has(Kinopoisk) {
            0.9
        } else if has(Tmdb) {
            0.8
        } else if anime {
            0.5
        } else {
            0.
        };
        let count = data.sources.len() as f64;
        let authority = data
            .sources
            .iter()
            .map(|s| match s.provider.as_str() {
                "tmdb" => 0.95,
                "wikidata" | "anilist" | "shikimori" => 0.9,
                "cinemeta" | "tvmaze" => 0.75,
                _ => 0.3,
            })
            .sum::<f64>()
            / count;
        let raw = base
            + best * 0.2
            + if exact { 0.3 } else { 0. }
            + popularity * 0.15
            + rating * 0.03
            + ids * 0.2
            + count.min(3.) / 3. * 0.02
            + authority * 0.1;
        0.5 + raw / (raw + 1.) * 0.5
    };
    let priority = [Addon, Cinemeta, Maze, Wiki, Shiki, Ani]
        .iter()
        .position(|p| p.name() == c.provider)
        .unwrap_or(6);
    Ranked {
        data,
        score,
        relevance: best,
        family,
        local,
        priority,
    }
}
pub(super) fn rank(rows: &[Row], q: &SearchQuery, warnings: &mut Vec<Value>) -> Vec<Metadata> {
    let entries: Vec<_> = rows.iter().map(|r| r.candidate.clone()).collect();
    let query = MergeQuery {
        title: q.title.clone(),
        language: Some("ru".into()),
        r#type: q.r#type,
        ..Default::default()
    };
    let mut notes = vec![];
    let title = normalize_title(q.title.as_deref().unwrap_or(""));
    let mut ranked: Vec<_> = merge_search(&entries, &query, &mut notes)
        .into_iter()
        .map(|g| score(g, &title, rows, &entries))
        .filter(|r| q.title.is_none() || r.relevance > 0.)
        .collect();
    warnings.extend(notes.iter().map(|w| json!(w)));
    ranked.sort_by(|a, b| {
        b.local
            .cmp(&a.local)
            .then(b.score.total_cmp(&a.score))
            .then(a.priority.cmp(&b.priority))
            .then_with(|| {
                if title.is_empty() {
                    std::cmp::Ordering::Equal
                } else {
                    a.data
                        .item
                        .title
                        .to_lowercase()
                        .cmp(&b.data.item.title.to_lowercase())
                }
            })
    });
    if !title.is_empty() {
        let end = ranked.len().min(10);
        for i in 2..end {
            let same = |a: &Ranked, b: &Ranked| {
                a.family == b.family && a.data.item.r#type == b.data.item.r#type
            };
            let crowded = |a: &Ranked| ranked[..i].iter().filter(|b| same(a, b)).count() >= 2;
            let a = &ranked[i];
            if crowded(a)
                && let Some(j) = (i + 1..end).find(|&j| {
                    let b = &ranked[j];
                    !crowded(b) && b.score >= a.score - 0.03 && b.relevance >= a.relevance - 0.05
                })
            {
                ranked[i..=j].rotate_right(1)
            }
        }
    }
    ranked.into_iter().map(|r| r.data).collect()
}
