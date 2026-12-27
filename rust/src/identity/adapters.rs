use super::*;
use MediaType::*;
use serde_json::json;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdentitySource {
    Wiki,
    Ani,
    Shiki,
    Cinema,
    Aderom,
}
use IdentitySource::*;
pub const IDENTITY_SOURCES: [IdentitySource; 5] = [Wiki, Ani, Shiki, Cinema, Aderom];
const WIKI: &str = "https://www.wikidata.org/w/api.php?action=";
const AGENT: &str = "MediaEngine/2.0.1 (https://github.com/Yaneart/media-engine)";

impl IdentitySource {
    pub fn name(self) -> &'static str {
        match self {
            Wiki => "wikidata-identity",
            Ani => "anilist-identity",
            Shiki => "shikimori-identity",
            Cinema => "shikimori-cinema-identity",
            Aderom => "aderom-identity",
        }
    }
    pub(super) fn anchor(self, kind: MediaType, ids: &ExternalIds) -> Option<Anchor> {
        let keys: &[_] = match (self, kind) {
            (Wiki | Ani, Anime) => &[AniList, MyAnimeList],
            (Wiki, _) => &[Imdb, Tmdb, Kinopoisk, Wikidata],
            (Shiki | Cinema, Anime) => &[Shikimori, MyAnimeList],
            (Aderom, Anime | Series) => &[Kinopoisk],
            _ => return None,
        };
        keys.iter().find_map(|&namespace| {
            Some(Anchor {
                namespace,
                value: ids.get(&namespace)?.clone(),
            })
        })
    }
    pub(super) async fn lookup<F: Future<Output = Result<Vec<u8>, Error>>>(
        self,
        kind: MediaType,
        anchor: &Anchor,
        cache: &mut Vec<(IdentityRequest, Value)>,
        fetch: &mut impl FnMut(IdentityRequest) -> F,
    ) -> Result<ExternalIds, Error> {
        let value = &anchor.value;
        let request = |url, body| IdentityRequest {
            source: self.name(),
            url,
            body,
            user_agent: matches!(self, Wiki | Shiki | Cinema).then_some(AGENT),
            max_bytes: 1024
                * match self {
                    Wiki => 1024,
                    Shiki | Cinema => 256,
                    _ => 64,
                },
        };
        let empty = ExternalIds::new();
        let req = match self {
            Ani => {
                let Ok(id) = value.parse::<i32>() else {
                    return Ok(empty);
                };
                let key = if anchor.namespace == AniList {
                    "id"
                } else {
                    "idMal"
                };
                request(
                    "https://graphql.anilist.co/".into(),
                    Some(json!({
                        "query":"query ($id: Int, $idMal: Int) { Media(id: $id, idMal: $idMal, type: ANIME) { id idMal } }",
                        "variables":{(key):id}
                    })),
                )
            }
            Shiki | Cinema => {
                let suffix = if self == Cinema {
                    "/external_links"
                } else {
                    ""
                };
                request(
                    format!("https://shikimori.one/api/animes/{value}{suffix}"),
                    None,
                )
            }
            Aderom => request(format!("https://aderom.net/api/{value}"), None),
            Wiki => {
                let entity = if anchor.namespace == Wikidata {
                    value.clone()
                } else {
                    let prop = property(anchor.namespace, kind);
                    let url = format!(
                        "{WIKI}query&list=search&srsearch=haswbstatement%3A{prop}%3D{value}&srnamespace=0&srlimit=2&srprop=&format=json"
                    );
                    let response = read(request(url, None), cache, fetch).await?;
                    let q = &response["query"];
                    if q["searchinfo"]["totalhits"] != 1
                        || q["search"].as_array().map(Vec::len) != Some(1)
                    {
                        return Ok(empty);
                    }
                    let Some(id) = normalize_id(Wikidata, &q["search"][0]["title"]) else {
                        return Ok(empty);
                    };
                    id
                };
                let url = format!("{WIKI}wbgetentities&ids={entity}&props=claims&format=json");
                let response = read(request(url, None), cache, fetch).await?;
                let item = &response["entities"][&entity];
                if item["id"] != entity {
                    return Ok(empty);
                }
                return Ok(wiki_ids(kind, item, entity));
            }
        };
        let data = read(req, cache, fetch).await?;
        Ok(match self {
            Ani => fields(
                &data["data"]["Media"],
                &[(AniList, "id"), (MyAnimeList, "idMal")],
            ),
            Shiki => fields(data, &[(Shikimori, "id"), (MyAnimeList, "myanimelist_id")]),
            Cinema => cinema_ids(data),
            Aderom => {
                let category = data["category"].as_str().unwrap_or_default().to_lowercase();
                if data["error"] == "not found"
                    || category.contains("аниме") != (kind == Anime)
                    || (kind == Series && !category.contains("сериал"))
                {
                    return Ok(empty);
                }
                fields(
                    data,
                    &[
                        (Kinopoisk, "kinopoisk_id"),
                        (Imdb, "imdb_id"),
                        (MyAnimeList, "myanimelist_id"),
                        (WorldArt, "worldart_id"),
                    ],
                )
            }
            Wiki => unreachable!(),
        })
    }
}

async fn read<'a, F: Future<Output = Result<Vec<u8>, Error>>>(
    req: IdentityRequest,
    cache: &'a mut Vec<(IdentityRequest, Value)>,
    fetch: &mut impl FnMut(IdentityRequest) -> F,
) -> Result<&'a Value, Error> {
    if let Some(i) = cache.iter().position(|(r, _)| r == &req) {
        return Ok(&cache[i].1);
    }
    let bytes = fetch(req.clone()).await?;
    if bytes.len() > req.max_bytes {
        return Err(Error::Providers(vec![]));
    }
    let data: Value = serde_json::from_slice(&bytes).map_err(|_| Error::Providers(vec![]))?;
    if req.source == Ani.name() && data["errors"].as_array().is_some_and(|e| !e.is_empty()) {
        return Err(Error::Providers(vec![]));
    }
    cache.push((req, data));
    Ok(&cache.last().unwrap().1)
}
fn fields(data: &Value, names: &[(Namespace, &str)]) -> ExternalIds {
    names
        .iter()
        .filter_map(|&(key, name)| Some((key, normalize_id(key, &data[name])?)))
        .collect()
}
fn property(key: Namespace, kind: MediaType) -> &'static str {
    match key {
        Imdb => "P345",
        Kinopoisk => "P2603",
        MyAnimeList => "P4086",
        AniList => "P8729",
        Tmdb if kind == Movie => "P4947",
        Tmdb => "P4983",
        Wikidata => "P31",
        _ => unreachable!(),
    }
}
fn wiki_ids(kind: MediaType, item: &Value, entity: String) -> ExternalIds {
    let values = |key| {
        item["claims"][property(key, kind)]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|s| s["rank"] != "deprecated")
            .filter_map(|s| {
                let v = &s["mainsnak"]["datavalue"]["value"];
                normalize_id(
                    key,
                    if key == Wikidata && v.is_object() {
                        &v["id"]
                    } else {
                        v
                    },
                )
            })
            .collect::<BTreeSet<_>>()
    };
    let mut ids = ExternalIds::new();
    let keys: &[_] = if kind == Anime {
        &[Imdb, Kinopoisk, MyAnimeList, AniList]
    } else {
        let types = values(Wikidata);
        let movie = types
            .iter()
            .any(|s| matches!(s.as_str(), "Q11424" | "Q506240"));
        let series = types
            .iter()
            .any(|s| matches!(s.as_str(), "Q5398426" | "Q1259759" | "Q15416"));
        if movie == series || movie != (kind == Movie) {
            return ids;
        }
        &[Imdb, Tmdb, Kinopoisk]
    };
    ids.insert(Wikidata, entity);
    for &key in keys {
        let mut found = values(key);
        if found.len() == 1 {
            ids.insert(key, found.pop_first().unwrap());
        }
    }
    ids
}

fn cinema_ids(data: &Value) -> ExternalIds {
    let mut records = BTreeSet::new();
    let mut mal = BTreeSet::new();
    let mut kp = BTreeSet::new();
    for link in data.as_array().into_iter().flatten() {
        if link["entry_type"] != "Anime" {
            continue;
        }
        let Some(id) = normalize_id(Shikimori, &link["entry_id"]) else {
            continue;
        };
        records.insert(id);
        let url = link["url"]
            .as_str()
            .unwrap_or_default()
            .to_ascii_lowercase();
        let Some(rest) = url
            .strip_prefix("https://")
            .or_else(|| url.strip_prefix("http://"))
        else {
            continue;
        };
        let Some((site, path)) = rest.strip_prefix("www.").unwrap_or(rest).split_once('/') else {
            continue;
        };
        let Some((segment, tail)) = path.split_once('/') else {
            continue;
        };
        let raw = tail.split(['/', '?', '#']).next().unwrap_or_default();
        if raw.starts_with('0') || !raw.bytes().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let Some(id) = normalize_id(Kinopoisk, &json!(raw)) else {
            continue;
        };
        match (link["kind"].as_str(), site, segment) {
            (Some("kinopoisk"), "kinopoisk.ru", "film" | "series") => {
                kp.insert(id);
            }
            (Some("myanimelist"), "myanimelist.net", "anime") => {
                mal.insert(id);
            }
            _ => (),
        }
    }
    let mut ids = ExternalIds::new();
    if records.len() == 1 && kp.len() == 1 {
        ids.insert(Shikimori, records.pop_first().unwrap());
        ids.insert(Kinopoisk, kp.pop_first().unwrap());
        if mal.len() == 1 {
            ids.insert(MyAnimeList, mal.pop_first().unwrap());
        }
    }
    ids
}
