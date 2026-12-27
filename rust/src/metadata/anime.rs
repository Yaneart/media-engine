use super::*;
const REST: &str = "https://shikimori.one/api";
const SHIKI: &str = "id malId name russian english japanese synonyms description kind episodes episodesAired score status airedOn { date year } releasedOn { date } poster { originalUrl mainUrl } screenshots { originalUrl } genres { id name russian }";
const ANI: &str = "id idMal title { romaji english native } synonyms format status episodes duration startDate { year month day } endDate { year month day } description(asHtml:false) averageScore popularity isAdult countryOfOrigin coverImage { extraLarge large } bannerImage genres";

fn shiki_image(v: &Value) -> Option<String> {
    let path = ["original", "preview", "x96", "x48"]
        .iter()
        .find_map(|k| v[k].as_str())?;
    if path.starts_with('/') {
        image(&json!(format!("https://shikimori.one{path}")))
    } else {
        image(&json!(path))
    }
}
fn description(v: &Value) -> Option<String> {
    let raw = string(v)?;
    let mut output = String::new();
    for part in raw.split_inclusive(']') {
        if let Some((prefix, tag)) = part.rsplit_once('[')
            && tag.ends_with(']')
            && ["character", "person", "anime", "manga"].contains(
                &tag.trim_start_matches('/')
                    .split(['=', ']'])
                    .next()?
                    .to_lowercase()
                    .as_str(),
            )
        {
            output.push_str(prefix)
        } else {
            output.push_str(part)
        }
    }
    string(&json!(output))
}
fn shiki(p: MetadataProvider, v: &Value) -> Option<Row> {
    let id = normalize_id(Shikimori, &v["id"])?;
    let rest = p == Shiki;
    let title = string(&v["russian"]).or_else(|| string(&v["name"]))?;
    let mut ids = ExternalIds::from([(Shikimori, id.clone())]);
    if let Some(mal) = normalize_id(
        MyAnimeList,
        &v[if rest { "myanimelist_id" } else { "malId" }],
    ) {
        ids.insert(MyAnimeList, mal);
    } else if !rest {
        return None;
    }
    let host = if rest { "one" } else { "io" };
    let mut r = Row::new(
        p,
        Anime,
        &id,
        title,
        ids,
        format!("https://shikimori.{host}/animes/{id}"),
    );
    r.candidate.original_title = string(&v["name"]);
    for key in ["name", "english", "japanese", "synonyms"] {
        r.alias(&v[key]);
        for a in list(&v[key]) {
            r.alias(a)
        }
    }
    if rest {
        r.date(string(&v["aired_on"]));
        r.fields.poster = shiki_image(&v["image"]);
        r.fields.backdrop = list(&v["screenshots"]).iter().find_map(shiki_image);
        r.fields.released_on = string(&v["released_on"]);
        r.fields.short_description = string(&v["description_source"]);
        r.fields.runtime_minutes = number(&v["duration"]);
        r.fields.countries.push("JP".into());
        r.fields.languages.push("ja".into());
        r.fields.age_rating = string(&v["rating"]);
    } else {
        r.date(string(&v["airedOn"]["date"]));
        r.candidate.year = number(&v["airedOn"]["year"])
            .and_then(|n| n.try_into().ok())
            .or(r.candidate.year);
        r.fields.released_on = string(&v["releasedOn"]["date"]);
        r.fields.poster =
            image(&v["poster"]["originalUrl"]).or_else(|| image(&v["poster"]["mainUrl"]));
        r.fields.backdrop = list(&v["screenshots"])
            .iter()
            .find_map(|s| image(&s["originalUrl"]));
    }
    r.fields.description = description(&v["description"]);
    if !rest {
        r.fields.description = r.fields.description.map(|s| s.replace(['[', ']'], ""));
    }
    r.fields.genres = genres(&v["genres"]);
    r.fields.episodes_count = number(&v["episodes"]).max(number(
        &v[if rest {
            "episodes_aired"
        } else {
            "episodesAired"
        }],
    ));
    r.fields.anime_kind = kind(&v["kind"]);
    r.fields.status = match status(&v["status"]) {
        Some("released") if rest => Some("ended"),
        s => s,
    };
    let votes = list(&v["rates_scores_stats"])
        .iter()
        .filter_map(|s| s["value"].as_u64())
        .reduce(u64::saturating_add);
    r.rating("shikimori", &v["score"], votes);
    Some(r)
}
fn kind(v: &Value) -> Option<String> {
    Some(
        match v.as_str()?.to_lowercase().as_str() {
            "tv_short" => "tv",
            k @ ("tv" | "movie" | "ova" | "ona" | "special" | "music") => k,
            _ => "unknown",
        }
        .into(),
    )
}
fn persons(roles: &Value) -> Vec<Value> {
    let mut result = vec![];
    for key in ["character", "person"] {
        for role in list(roles) {
            let person = &role[key];
            let Some(name) = string(&person["russian"]).or_else(|| string(&person["name"])) else {
                continue;
            };
            let mut tags = vec![];
            if key == "character" {
                tags.push("voice_actor")
            } else {
                for label in list(&role["roles"]).iter().filter_map(string) {
                    let tag = match label.to_lowercase().as_str() {
                        "director" => "director",
                        "producer" => "producer",
                        "music" => "composer",
                        "mangaka" | "original creator" | "screenwriter" => "writer",
                        _ => "unknown",
                    };
                    if !tags.contains(&tag) {
                        tags.push(tag)
                    }
                }
                if tags.is_empty() {
                    tags.push("unknown")
                }
            }
            result.push(json!({
                "person":{"name":name,"originalName":string(&person["name"]),"photo":shiki_image(&person["image"])},
                "roles":tags,"characterName":(key=="character").then_some(&name)
            }));
            if result.len() == 20 {
                return result;
            }
        }
    }
    result
}
fn ani_date(v: &Value) -> Option<String> {
    Some(format!(
        "{:04}-{:02}-{:02}",
        number(&v["year"])?,
        number(&v["month"]).unwrap_or(1),
        number(&v["day"]).unwrap_or(1)
    ))
}
fn ani(v: &Value) -> Option<Row> {
    let id = normalize_id(AniList, &v["id"])?;
    let mut ids = ExternalIds::from([(AniList, id.clone())]);
    if let Some(mal) = normalize_id(MyAnimeList, &v["idMal"]) {
        ids.insert(MyAnimeList, mal);
    }
    let title = &v["title"];
    let mut r = Row::new(
        Ani,
        Anime,
        &id,
        string(&title["english"]).or_else(|| string(&title["romaji"]))?,
        ids,
        format!("https://anilist.co/anime/{id}"),
    );
    r.candidate.original_title = string(&title["romaji"]);
    for a in [&title["romaji"], &title["native"]]
        .into_iter()
        .chain(list(&v["synonyms"]))
    {
        r.alias(a)
    }
    r.candidate.year = number(&v["startDate"]["year"]).and_then(|n| n.try_into().ok());
    let f = &mut r.fields;
    f.release_date = ani_date(&v["startDate"]);
    f.released_on = ani_date(&v["endDate"]);
    f.poster = image(&v["coverImage"]["extraLarge"]).or_else(|| image(&v["coverImage"]["large"]));
    f.backdrop = image(&v["bannerImage"]);
    f.description = string(&v["description"]);
    f.genres = genres(&v["genres"]);
    f.anime_kind = kind(&v["format"]);
    f.status = status(&v["status"]);
    f.runtime_minutes = number(&v["duration"]);
    f.episodes_count = number(&v["episodes"]);
    if let Some(country) = string(&v["countryOfOrigin"]) {
        if country == "JP" {
            f.languages.push("ja".into())
        }
        f.countries.push(country)
    }
    r.rating("aniList", &v["averageScore"], v["popularity"].as_u64());
    Some(r)
}

impl<F, R> MetadataClient<F>
where
    F: FnMut(IdentityRequest) -> R,
    R: Future<Output = Result<Vec<u8>, Error>>,
{
    async fn ani_lookup(&mut self, ids: &ExternalIds, related: bool) -> Result<Value, Error> {
        let (key, raw) = if let Some(id) = ids.get(&AniList) {
            ("id", id)
        } else {
            ("idMal", &ids[&MyAnimeList])
        };
        let id = raw
            .parse::<i32>()
            .map_err(|_| Ani.error(FailureCode::ProviderNotSupported))?;
        let vars = json!({(key):id});
        let fields = if related {
            format!("relations {{ edges {{ relationType node {{ type {ANI} }} }} }}")
        } else {
            ANI.into()
        };
        let query = format!(
            "query ($id:Int,$idMal:Int) {{ Media(id:$id,idMal:$idMal,type:ANIME) {{ {fields} }} }}"
        );
        let data = self.graphql(Ani, &query, vars).await?;
        data.get("Media").cloned().ok_or_else(|| Ani.invalid())
    }
    pub(super) async fn anime_details(
        &mut self,
        p: MetadataProvider,
        ids: &ExternalIds,
    ) -> Result<Option<Row>, Error> {
        if p == Ani {
            return Ok(ani(&self.ani_lookup(ids, false).await?));
        }
        let id = ids
            .get(&Shikimori)
            .or_else(|| ids.get(&MyAnimeList))
            .ok_or(Error::InvalidQuery)?;
        if p == Graphql {
            let data = self
                .graphql(
                    p,
                    &format!("query ($ids:String!) {{ animes(ids:$ids,limit:2) {{ {SHIKI} }} }}"),
                    json!({"ids":id}),
                )
                .await?;
            let mut rows = array(p, &data["animes"])?
                .iter()
                .filter_map(|v| shiki(p, v))
                .filter(|r| {
                    [Shikimori, MyAnimeList]
                        .iter()
                        .all(|k| ids.get(k).is_none_or(|v| r.candidate.ids.get(k) == Some(v)))
                });
            let first = rows.next();
            return Ok(first.filter(|_| rows.next().is_none()));
        }
        let path = format!("{REST}/animes/{id}");
        let data = self.get(p, &path, Value::Null).await?;
        let Some(mut row) = shiki(p, &data) else {
            return Ok(None);
        };
        if ids
            .get(&MyAnimeList)
            .is_some_and(|v| row.candidate.ids.get(&MyAnimeList) != Some(v))
        {
            return Ok(None);
        }
        row.fields.persons = persons(&optional(
            self.get(p, &format!("{path}/roles"), Value::Null).await,
        )?);
        let shots = optional(
            self.get(p, &format!("{path}/screenshots"), Value::Null)
                .await,
        )?;
        if !list(&shots).is_empty() {
            row.fields.backdrop = list(&shots).iter().find_map(shiki_image)
        }
        Ok(Some(row))
    }
    pub(super) async fn anime_search(
        &mut self,
        p: MetadataProvider,
        q: &SearchQuery,
        target: usize,
    ) -> Result<Vec<Row>, Error> {
        let mut rows = vec![];
        let mut genre = None;
        if let Some(g) = &q.genre
            && (p == Shiki || p == Graphql && q.title.is_none())
        {
            let data = if p == Shiki {
                self.get(p, &format!("{REST}/genres"), Value::Null).await?
            } else {
                self.graphql(
                    p,
                    "query { genres(entryType: Anime) { id name russian } }",
                    json!({}),
                )
                .await?["genres"]
                    .take()
            };
            genre = array(p, &data)?
                .iter()
                .find(|v| {
                    (p != Shiki
                        || ["entry_type", "kind"].iter().any(|k| {
                            v[k].as_str()
                                .is_some_and(|s| s.eq_ignore_ascii_case("anime"))
                        }))
                        && ["name", "russian"]
                            .iter()
                            .filter_map(|k| string(&v[k]))
                            .any(|n| {
                                genre_key(&n) == genre_key(g)
                                    || genre_key(g) == "thriller" && n == "Suspense"
                            })
                })
                .and_then(|v| normalize_id(Shikimori, &v["id"]));
            if genre.is_none() {
                return Ok(rows);
            }
        }
        let size = target.min(50);
        for page in 1..=target.div_ceil(size) {
            let (data, more) = match p {
                Ani => {
                    let sort = if q.title.is_some() {
                        "SEARCH_MATCH,POPULARITY_DESC"
                    } else {
                        "POPULARITY_DESC,SCORE_DESC"
                    };
                    let query=format!("query ($page:Int!, $search:String, $perPage:Int!, $isAdult:Boolean,
                        $year:Int, $genre:String, $minimumScore:Int) {{
                        Page(page:$page, perPage:$perPage) {{
                            pageInfo {{ hasNextPage }}
                            media(search:$search, type:ANIME, seasonYear:$year, genre:$genre,
                                  averageScore_greater:$minimumScore, isAdult:$isAdult, sort:[{sort}]) {{ {ANI} }}
                        }} }}");
                    let vars = json!({
                        "page":page,"perPage":size,"search":q.title,"year":q.year,"genre":q.genre,
                        "minimumScore":q.minimum_rating.map(|n|(n*10.).ceil() as i32-1),"isAdult":false
                    });
                    let mut d = self.graphql(p, &query, vars).await?;
                    let media = d
                        .pointer_mut("/Page/media")
                        .ok_or_else(|| p.invalid())?
                        .take();
                    (media, d["Page"]["pageInfo"]["hasNextPage"] == true)
                }
                Graphql => {
                    let (query, vars) = if let Some(title) = &q.title {
                        let query = format!(
                            "query ($search:String!, $limit:Int!) {{
                            animes(search:$search, limit:$limit) {{ {SHIKI} }}
                        }}"
                        );
                        (query, json!({"search":title,"limit":size}))
                    } else {
                        let query=format!("query ($page:Int!, $limit:Int!, $season:SeasonString, $genre:String, $score:Int) {{
                            animes(page:$page,limit:$limit,order:ranked,season:$season,genre:$genre,score:$score) {{ {SHIKI} }}
                        }}");
                        let vars = json!({
                            "page":page,"limit":size,"genre":genre,"season":q.year.map(|y|y.to_string()),
                            "score":q.minimum_rating.map(|n|n.floor() as u8)
                        });
                        (query, vars)
                    };
                    let mut d = self.graphql(p, &query, vars).await?;
                    (d["animes"].take(), q.title.is_none())
                }
                _ => {
                    let params = json!({
                        "page":page,"limit":size,"season":q.year,"genre":genre,"search":q.title,
                        "score":q.minimum_rating.map(|n|n.to_string()),"order":"popularity",
                        "kind":"tv,movie,ova,ona,special,music","censored":false
                    });
                    (self.get(p, &format!("{REST}/animes"), params).await?, true)
                }
            };
            for v in array(p, &data)? {
                let Some(mut r) = (if p == Ani { ani(v) } else { shiki(p, v) }) else {
                    continue;
                };
                if p == Graphql && (r.fields.poster.is_none() || r.candidate.year.is_none()) {
                    continue;
                }
                if p == Shiki {
                    r.candidate.ids.remove(&MyAnimeList);
                }
                if genre.is_some() {
                    r.fields.genres.extend(q.genre.clone())
                }
                if (if p == Graphql {
                    q.year.is_none() || q.year == r.candidate.year
                } else {
                    q.matches(&r.candidate, &r.fields)
                }) && !rows
                    .iter()
                    .any(|old: &Row| old.candidate.id == r.candidate.id)
                {
                    rows.push(r)
                }
                if rows.len() >= target {
                    break;
                }
            }
            if !more || rows.len() >= target || p == Shiki && list(&data).len() < size {
                break;
            }
        }
        if p == Shiki {
            for batch in rows.chunks_mut(50) {
                let ids = batch
                    .iter()
                    .map(|r| r.candidate.ids[&Shikimori].as_str())
                    .collect::<Vec<_>>()
                    .join(",");
                let query = "query ($ids:String!) { animes(ids:$ids,limit:50) { id description genres { id name russian } } }";
                let d = optional(self.graphql(p, query, json!({"ids":ids})).await)?;
                for r in batch {
                    if let Some(v) = list(&d["animes"])
                        .iter()
                        .find(|v| scalar(&v["id"]) == r.candidate.ids[&Shikimori])
                    {
                        r.fields.description = description(&v["description"]);
                        r.fields.genres.extend(genres(&v["genres"]));
                    }
                }
            }
        }
        Ok(rows)
    }
    async fn shiki_related(&mut self, q: &RelatedQuery) -> Result<(Vec<Relation>, usize), Error> {
        let id = &q.ids[&Shikimori];
        let max_bytes = 2 * 1024 * 1024;

        (self.fetch)(IdentityRequest {
            source: Shiki.name(),
            url: format!("{REST}/animes/{id}/related"),
            body: None,
            user_agent: Some("MediaEngine/2.0.1 (https://github.com/Yaneart/media-engine)"),
            max_bytes,
        })
        .await
        .and_then(|bytes| {
            if bytes.len() > max_bytes {
                Err(Shiki.error(FailureCode::ProviderResponseTooLarge))
            } else {
                crate::related::decode_related(&bytes, q.limit)
            }
        })
    }
    pub async fn related(
        &mut self,
        q: RelatedQuery,
    ) -> Result<MetadataResponse<Vec<Relation>>, Error> {
        if q.r#type != Anime || q.language != "ru" || q.limit > 100 || !valid_ids(&q.ids) {
            return Err(Error::InvalidQuery);
        }
        let mut response = MetadataResponse::new(vec![]);
        if q.limit == 0 {
            return Ok(response);
        }
        let shiki = self.providers.contains(&Shiki) && q.ids.contains_key(&Shikimori);
        let use_ani = self.providers.contains(&Ani) && Ani.supports(Some(Anime), &q.ids);
        let (left, right) = if let Some(engine) = &self.engine {
            let limits = engine.limits();
            let mut left = engine.client();
            let mut right = engine.client();
            futures_util::future::try_join(
                limits.optional(Shiki.name(), shiki, left.shiki_related(&q)),
                limits.optional(Ani.name(), use_ani, right.ani_lookup(&q.ids, true)),
            )
            .await?
        } else {
            let left = if shiki {
                Some(self.shiki_related(&q).await)
            } else {
                None
            };
            if matches!(left, Some(Err(Error::Cancelled))) {
                return Err(Error::Cancelled);
            }
            let right = if use_ani {
                Some(self.ani_lookup(&q.ids, true).await)
            } else {
                None
            };
            (left, right)
        };
        if let Some(result) = left
            && let Some((relations, count)) = response.record(Shiki, result)?
        {
            response.counts.insert(Shiki.name(), count);
            response.data = relations;
        }
        if let Some(result) = right
            && let Some(data) = response.record(Ani, result)?
        {
            let count = response.counts.entry(Ani.name()).or_default();
            for edge in list(&data["relations"]["edges"])
                .iter()
                .take(q.limit.into())
            {
                let node = &edge["node"];
                if node["type"] != "ANIME" {
                    continue;
                }
                let Some(row) = ani(node) else { continue };
                *count += 1;
                let kind = match edge["relationType"]
                    .as_str()
                    .unwrap_or("")
                    .to_lowercase()
                    .as_str()
                {
                    "parent" => "parent_story",
                    s @ ("adaptation" | "alternative" | "character" | "compilation"
                    | "contains" | "prequel" | "sequel" | "side_story" | "source"
                    | "spin_off" | "summary") => s,
                    _ => "other",
                }
                .to_string();
                let source = row.source();
                let c = row.candidate;
                if let Some(existing) = response.data.iter_mut().find(|r| {
                    r.kind == kind && c.ids.iter().any(|(k, v)| r.item.ids.get(k) == Some(v))
                }) {
                    for alias in c.alternative_titles {
                        if !existing.item.alternative_titles.contains(&alias) {
                            existing.item.alternative_titles.push(alias)
                        }
                    }
                    continue;
                }
                response.data.push(Relation {
                    kind,
                    sources: vec![source],
                    item: RelatedItem {
                        id: c.id,
                        r#type: Anime,
                        ids: c.ids,
                        title: c.title,
                        original_title: c.original_title,
                        alternative_titles: c.alternative_titles,
                        year: c.year,
                        release_date: row.fields.release_date,
                        anime_kind: row.fields.anime_kind,
                        episodes_count: row.fields.episodes_count,
                        status: row.fields.status,
                    },
                });
            }
        }
        response.data.truncate(q.limit.into());
        response.finish()
    }
}
