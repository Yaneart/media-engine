//! Identity fields only. Members retain provider order for downstream metadata selection.
use crate::{
    ExternalIds,
    MediaType::{self, *},
    Namespace::{self, *},
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use unicode_normalization::UnicodeNormalization;

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub provider: String,
    pub id: String,
    pub r#type: MediaType,
    pub title: String,
    pub original_title: Option<String>,
    #[serde(default)]
    pub alternative_titles: Vec<String>,
    pub year: Option<u16>,
    #[serde(default)]
    pub ids: ExternalIds,
}
impl Candidate {
    pub(crate) fn titles(&self) -> impl Iterator<Item = &str> {
        std::iter::once(&self.title)
            .chain(&self.original_title)
            .chain(&self.alternative_titles)
            .map(String::as_str)
            .filter(|v| !v.trim().is_empty())
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct MergeQuery {
    pub r#type: Option<MediaType>,
    pub ids: ExternalIds,
    pub title: Option<String>,
    pub language: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Merged<'a> {
    pub item: Candidate,
    pub members: Vec<&'a Candidate>,
    /// Providers of selected fields, including each alternative title in output order.
    pub origins: Origins<'a>,
}
#[derive(Debug, Default, Serialize)]
pub struct Origins<'a> {
    pub title: &'a str,
    pub original_title: Option<&'a str>,
    pub alternative_titles: Vec<&'a str>,
    pub year: Option<&'a str>,
    pub ids: BTreeMap<Namespace, &'a str>,
    /// None when the query alone supplies the type.
    pub r#type: Option<&'a str>,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct Warning<'a> {
    pub provider: &'a str,
    pub code: &'static str,
    pub namespace: Option<Namespace>,
}

const STRONG: [Namespace; 5] = [Imdb, Tmdb, Kinopoisk, Shikimori, MyAnimeList];
const ANIME: [Namespace; 3] = [Shikimori, MyAnimeList, AniList];
fn shared(a: &ExternalIds, b: &ExternalIds, keys: &[Namespace]) -> bool {
    keys.iter()
        .any(|k| a.contains_key(k) && a.get(k) == b.get(k))
}
fn conflicts<'a>(a: &'a ExternalIds, b: &'a ExternalIds) -> impl Iterator<Item = Namespace> + 'a {
    STRONG
        .into_iter()
        .filter(|k| a.contains_key(k) && b.contains_key(k) && a[k] != b[k])
}
pub fn normalize_title(text: &str) -> String {
    text.nfkd()
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .flat_map(char::to_lowercase)
        .map(|c| {
            if matches!(c, 'a'..='z' | '0'..='9' | 'а'..='я' | 'ё') {
                c
            } else {
                ' '
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn prioritize(entries: &mut [&Candidate]) {
    let anime = entries.first().is_some_and(|e| e.r#type == Anime)
        && !entries.iter().any(|e| e.r#type == Series);
    entries.sort_by_key(|e| match e.provider.as_str() {
        "shikimori" if anime => 0,
        "anilist" if anime => 1,
        "tmdb" => 2,
        "cinemeta" => 3,
        "tvmaze" => 4,
        "wikidata" => 5,
        _ => 6,
    });
}

/// Return groups in encounter order. Ranking and pagination happen after enrichment.
pub fn merge_search<'a>(
    entries: &'a [Candidate],
    query: &MergeQuery,
    warnings: &mut Vec<Warning<'a>>,
) -> Vec<Merged<'a>> {
    let mut groups: Vec<Vec<usize>> = vec![];
    let titles: Vec<BTreeSet<_>> = entries
        .iter()
        .map(|e| {
            e.titles()
                .map(normalize_title)
                .filter(|t| !t.is_empty())
                .collect()
        })
        .collect();
    for (i, e) in entries.iter().enumerate() {
        let exact = groups.iter().position(|g| {
            g.iter().any(|&j| {
                let other = &entries[j];
                e.r#type == other.r#type && shared(&e.ids, &other.ids, &STRONG)
            })
        });
        let target = exact.or_else(|| {
            groups.iter().position(|g| {
                e.year.is_some()
                    && g.iter()
                        .all(|&j| conflicts(&e.ids, &entries[j].ids).next().is_none())
                    && g.iter().any(|&j| {
                        let other = &entries[j];
                        (e.r#type == Movie) == (other.r#type == Movie)
                            && e.year == other.year
                            && !titles[i].is_disjoint(&titles[j])
                    })
            })
        });
        if let Some(index) = target {
            groups[index].push(i)
        } else {
            groups.push(vec![i])
        }
    }
    groups
        .into_iter()
        .map(|g| {
            merge(
                g.into_iter().map(|i| &entries[i]).collect(),
                query,
                false,
                warnings,
            )
        })
        .collect()
}

pub fn merge_details<'a>(
    entries: &'a [Candidate],
    query: &MergeQuery,
    warnings: &mut Vec<Warning<'a>>,
) -> Option<Merged<'a>> {
    let mut sorted: Vec<_> = entries.iter().collect();
    prioritize(&mut sorted);
    let mut year = None;
    if query.r#type == Some(Anime) {
        year = sorted
            .iter()
            .find(|e| shared(&query.ids, &e.ids, &ANIME))
            .and_then(|e| e.year);
    }
    let mut kind = query.r#type;
    let mut ids = query.ids.clone();
    let mut accepted = vec![];
    for e in sorted {
        let mut warn = |code, namespace| {
            warnings.push(Warning {
                provider: &e.provider,
                code,
                namespace,
            })
        };
        if kind.is_some_and(|k| k != e.r#type && !(k == Anime && e.r#type == Series)) {
            warn("MEDIA_TYPE_CONFLICT", None);
            continue;
        }
        if year.zip(e.year).is_some_and(|(a, b)| a.abs_diff(b) > 1) {
            warn("MEDIA_IDENTITY_CONFLICT", None);
            continue;
        }
        if !shared(&ids, &e.ids, &STRONG) && conflicts(&ids, &e.ids).next().is_some() {
            for key in conflicts(&ids, &e.ids) {
                warn("EXTERNAL_ID_CONFLICT", Some(key))
            }
            continue;
        }
        kind.get_or_insert(e.r#type);
        year = year.or(e.year);
        for (&k, v) in &e.ids {
            ids.entry(k).or_insert_with(|| v.clone());
        }
        accepted.push(e);
    }
    (!accepted.is_empty()).then(|| merge(accepted, query, true, warnings))
}

fn display_title<'a>(
    entries: &[&'a Candidate],
    q: &MergeQuery,
    details: bool,
) -> (&'a str, &'a str) {
    let all: Vec<_> = entries
        .iter()
        .flat_map(|e| e.titles().map(|v| (v, e.provider.as_str())))
        .collect();
    let mut localized = vec![];
    if matches!(q.language.as_deref(), Some("ru" | "ru-RU")) {
        localized.extend(all.iter().copied().filter(|(v, _)| {
            v.to_lowercase().contains(['ё', 'і', 'ї', 'є', 'ґ'])
                || v.chars().any(|c| matches!(c, 'А'..='я'))
        }));
    }
    if details {
        let mut support = BTreeMap::<_, BTreeSet<_>>::new();
        for &(v, p) in &localized {
            support.entry(normalize_title(v)).or_default().insert(p);
        }
        if let Some(&pair) = localized
            .iter()
            .rev()
            .max_by_key(|(v, _)| support[&normalize_title(v)].len())
        {
            return pair;
        }
    }
    if let Some(title) = &q.title {
        let key = normalize_title(title);
        let choices = if localized.is_empty() {
            &all
        } else {
            &localized
        };
        if let Some(&pair) = choices
            .iter()
            .find(|(v, _)| !key.is_empty() && normalize_title(v) == key)
        {
            return pair;
        }
    }
    localized
        .first()
        .copied()
        .unwrap_or((&entries[0].title, &entries[0].provider))
}

fn merge<'a>(
    mut members: Vec<&'a Candidate>,
    query: &MergeQuery,
    details: bool,
    warnings: &mut Vec<Warning<'a>>,
) -> Merged<'a> {
    prioritize(&mut members);
    let primary = members[0];
    let anime = members.iter().any(|e| e.r#type == Anime)
        || (details
            && query.r#type == Some(Anime)
            && ANIME.iter().any(|k| query.ids.contains_key(k)));
    let kind = if anime { Anime } else { primary.r#type };
    let (title, provider) = display_title(&members, query, details);
    let mut origins = Origins {
        title: provider,
        r#type: members
            .iter()
            .find(|e| e.r#type == kind)
            .map(|e| e.provider.as_str()),
        ..Origins::default()
    };
    let mut item = Candidate {
        provider: primary.provider.clone(),
        id: primary.id.clone(),
        r#type: kind,
        title: title.into(),
        original_title: None,
        alternative_titles: vec![],
        year: None,
        ids: ExternalIds::new(),
    };
    let mut seen = BTreeSet::from([normalize_title(title), String::new()]);
    for e in &members {
        if item.original_title.is_none() && e.original_title.is_some() {
            item.original_title = e.original_title.clone();
            origins.original_title = Some(&e.provider);
        }
        for value in e.titles() {
            if seen.insert(normalize_title(value)) {
                item.alternative_titles.push(value.into());
                origins.alternative_titles.push(&e.provider);
            }
        }
        for (&key, value) in &e.ids {
            if matches!(key, Tvdb | Wikidata) {
                continue;
            }
            if let Some(prev) = item.ids.get(&key) {
                if value != prev {
                    warnings.push(Warning {
                        provider: &e.provider,
                        code: "EXTERNAL_ID_CONFLICT",
                        namespace: Some(key),
                    })
                }
            } else {
                item.ids.insert(key, value.clone());
                origins.ids.insert(key, &e.provider);
            }
        }
    }
    for e in &members {
        if let Some(year) = e.year {
            if item.year.is_none() {
                item.year = Some(year);
                origins.year = Some(&e.provider)
            } else if item.year != Some(year) {
                warnings.push(Warning {
                    provider: &e.provider,
                    code: "YEAR_CONFLICT",
                    namespace: None,
                })
            }
        }
    }
    Merged {
        item,
        members,
        origins,
    }
}
