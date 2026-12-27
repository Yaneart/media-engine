use super::*;
use std::collections::BTreeMap;
const API: &str = "https://api.themoviedb.org/3";
const ADDON: &str = "https://tmdb.stremio.ru";
const CINEMA: &str = "https://v3-cinemeta.strem.io";
const MAZE: &str = "https://api.tvmaze.com";

fn path(kind: MediaType) -> &'static str {
    if kind == Movie { "movie" } else { "tv" }
}
fn typ(kind: MediaType) -> &'static str {
    if kind == Movie { "movie" } else { "series" }
}
fn encode(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes())
        .collect::<String>()
        .replace('+', "%20")
}
fn tmdb_image(v: &Value) -> Option<String> {
    let s = v.as_str()?.strip_prefix('/')?;
    (!s.is_empty()).then(|| format!("https://image.tmdb.org/t/p/original/{s}"))
}
fn tmdb_genres(kind: MediaType) -> &'static [(u32, &'static str)] {
    if kind == Movie {
        &[
            (12, "Adventure"),
            (14, "Fantasy"),
            (16, "Animation"),
            (18, "Drama"),
            (27, "Horror"),
            (28, "Action"),
            (35, "Comedy"),
            (36, "History"),
            (37, "Western"),
            (53, "Thriller"),
            (80, "Crime"),
            (99, "Documentary"),
            (878, "Science Fiction"),
            (9648, "Mystery"),
            (10402, "Music"),
            (10749, "Romance"),
            (10751, "Family"),
            (10752, "War"),
        ]
    } else {
        &[
            (16, "Animation"),
            (18, "Drama"),
            (35, "Comedy"),
            (37, "Western"),
            (80, "Crime"),
            (99, "Documentary"),
            (9648, "Mystery"),
            (10751, "Family"),
            (10759, "Action & Adventure"),
            (10762, "Kids"),
            (10763, "News"),
            (10764, "Reality"),
            (10765, "Sci-Fi & Fantasy"),
            (10766, "Soap"),
            (10767, "Talk"),
            (10768, "War & Politics"),
        ]
    }
}
fn genre_id(kind: MediaType, name: &str) -> Option<u32> {
    let key = genre_key(name);
    let k = match (kind, key.as_str()) {
        (Series, "action" | "adventure") => "action & adventure",
        (Series, "fantasy" | "sci fi" | "science fiction") => "sci-fi & fantasy",
        (Series, "war") => "war & politics",
        (Series, "reality tv") => "reality",
        (Series, "talk show") => "talk",
        (_, "sci fi") => "science fiction",
        _ => &key,
    };
    tmdb_genres(kind)
        .iter()
        .find(|(_, n)| n.eq_ignore_ascii_case(k))
        .map(|v| v.0)
}
fn official(v: &Value, kind: MediaType) -> Option<Row> {
    let id = normalize_id(Tmdb, &v["id"])?;
    let movie = kind == Movie;
    let mut ids = ExternalIds::from([(Tmdb, id.clone())]);
    if let Some(imdb) = normalize_id(Imdb, &v["external_ids"]["imdb_id"])
        .or_else(|| normalize_id(Imdb, &v["imdb_id"]))
    {
        ids.insert(Imdb, imdb);
    }
    let mut r = Row::new(
        Official,
        kind,
        &id,
        string(&v[if movie { "title" } else { "name" }])?,
        ids,
        format!("https://www.themoviedb.org/{}/{id}", path(kind)),
    );
    r.candidate.original_title = string(
        &v[if movie {
            "original_title"
        } else {
            "original_name"
        }],
    );
    for t in list(&v["alternative_titles"][if movie { "titles" } else { "results" }]) {
        r.alias(&t["title"])
    }
    r.date(string(
        &v[if movie {
            "release_date"
        } else {
            "first_air_date"
        }],
    ));
    r.rating("tmdb", &v["vote_average"], v["vote_count"].as_u64());
    let f = &mut r.fields;
    f.poster = tmdb_image(&v["poster_path"]);
    f.backdrop = tmdb_image(&v["backdrop_path"]);
    f.description = string(&v["overview"]);
    f.genres = genres(&v["genres"]);
    for id in list(&v["genre_ids"]).iter().filter_map(number) {
        if let Some((_, name)) = tmdb_genres(kind).iter().find(|x| x.0 == id) {
            f.genres.push(name.to_string())
        }
    }
    f.status = status(&v["status"]);
    f.runtime_minutes = if movie {
        number(&v["runtime"])
    } else {
        list(&v["episode_run_time"]).iter().find_map(number)
    };
    f.seasons_count = number(&v["number_of_seasons"]);
    f.episodes_count = number(&v["number_of_episodes"]);
    for s in list(&v["seasons"]) {
        if let Some(n) = s["season_number"].as_u64() {
            f.seasons.push(json!({
                "number":n,"title":string(&s["name"]),"description":string(&s["overview"]),
                "episodesCount":number(&s["episode_count"]),"releaseDate":string(&s["air_date"]),
                "poster":tmdb_image(&s["poster_path"])
            }))
        }
    }
    Some(r)
}
fn addon(p: MetadataProvider, v: &Value, kind: MediaType) -> Option<Row> {
    if v["type"].as_str().is_some_and(|s| s != typ(kind)) {
        return None;
    }
    let (id, ids, url) = if p == Addon {
        let id = normalize_id(Tmdb, &json!(v["id"].as_str()?.strip_prefix("tmdb:")?))?;
        let mut ids = ExternalIds::from([(Tmdb, id.clone())]);
        if let Some(imdb) = normalize_id(Imdb, &v["imdb_id"]) {
            ids.insert(Imdb, imdb);
        }
        let url = format!("https://www.themoviedb.org/{}/{id}", path(kind));
        (id, ids, url)
    } else {
        let id = normalize_id(Imdb, &v["imdb_id"]).or_else(|| normalize_id(Imdb, &v["id"]))?;
        let mut ids = ExternalIds::from([(Imdb, id.clone())]);
        if let Some(tmdb) = normalize_id(Tmdb, &v["moviedb_id"]) {
            ids.insert(Tmdb, tmdb);
        }
        let url = format!("https://www.imdb.com/title/{id}/");
        (id, ids, url)
    };
    let mut r = Row::new(p, kind, &id, string(&v["name"])?, ids, url);
    r.candidate.year = ["year", "releaseInfo", "released"]
        .iter()
        .find_map(|k| scalar(&v[k]).get(..4)?.parse().ok());
    r.rating("imdb", &v["imdbRating"], None);
    let f = &mut r.fields;
    f.description = string(&v["description"]);
    f.poster = image(&v["poster"]);
    f.backdrop = image(&v["background"]);
    f.genres = genres(v.get("genres").unwrap_or(&v["genre"]));
    if p == Cinemeta {
        f.runtime_minutes =
            string(&v["runtime"]).and_then(|s| s.split_whitespace().next()?.parse().ok());
        if let Some(c) = string(&v["country"]) {
            f.countries = c.split(',').map(|s| s.trim().into()).collect()
        }
        for (k, tag) in [
            ("director", "director"),
            ("writer", "writer"),
            ("cast", "actor"),
        ] {
            for name in list(&v[k])
                .iter()
                .filter_map(string)
                .take(30 - f.persons.len())
            {
                f.persons
                    .push(json!({"person":{"name":name},"roles":[tag]}))
            }
        }
        if kind == Series {
            f.status = status(&v["status"]);
            let mut seasons = std::collections::BTreeSet::new();
            for e in list(&v["videos"]) {
                if let (Some(s), Some(_)) = (
                    number(&e["season"]),
                    number(&e["episode"]).or_else(|| number(&e["number"])),
                ) {
                    seasons.insert(s);
                    f.seasons_count = Some(seasons.len() as u32);
                    *f.episodes_count.get_or_insert(0) += 1;
                }
            }
        }
    }
    Some(r)
}
fn maze(v: &Value) -> Option<Row> {
    let id = number(&v["id"])?.to_string();
    let ids = ExternalIds::from([(Imdb, normalize_id(Imdb, &v["externals"]["imdb"])?)]);
    let mut r = Row::new(
        Maze,
        Series,
        &id,
        string(&v["name"])?,
        ids,
        image(&v["url"]).unwrap_or_else(|| format!("https://www.tvmaze.com/shows/{id}")),
    );
    r.date(string(&v["premiered"]));
    r.rating("tvmaze", &v["rating"]["average"], None);
    let f = &mut r.fields;
    f.genres = genres(&v["genres"]);
    f.poster = image(&v["image"]["original"]).or_else(|| image(&v["image"]["medium"]));
    f.description = string(&v["summary"]).map(|s| {
        s.split('<')
            .map(|part| part.split_once('>').map_or(part, |(_, s)| s))
            .collect::<Vec<_>>()
            .join(" ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .replace("&amp;", "&")
            .replace("&quot;", "\"")
            .replace("&#39;", "'")
    });
    f.runtime_minutes = number(&v["averageRuntime"]).or_else(|| number(&v["runtime"]));
    f.status = status(&v["status"]);
    for k in ["network", "webChannel"] {
        if let Some(c) = string(&v[k]["country"]["name"])
            && !f.countries.contains(&c)
        {
            f.countries.push(c)
        }
    }
    Some(r)
}
fn maze_seasons(data: &Value) -> Option<Vec<Value>> {
    let mut by_number = BTreeMap::new();
    for e in list(data) {
        if let (Some(s), Some(n)) = (number(&e["season"]), number(&e["number"])) {
            by_number.entry((s, n)).or_insert(e);
        }
    }
    let mut seasons = vec![];
    let mut episodes = vec![];
    for (i, ((s, n), e)) in by_number.into_iter().enumerate() {
        if s as usize == seasons.len() + 2 && !episodes.is_empty() {
            seasons.push(json!({"number":s-1,"episodesCount":episodes.len(),"episodes":episodes}));
            episodes.clear()
        }
        if s as usize != seasons.len() + 1 || n as usize != episodes.len() + 1 {
            return None;
        }
        episodes.push(json!({
            "episodeNumber":n,"seasonNumber":s,"absoluteNumber":i+1,"title":string(&e["name"]),
            "releaseDate":string(&e["airdate"]),"runtimeMinutes":number(&e["runtime"])
        }))
    }
    if episodes.is_empty() {
        return None;
    }
    seasons
        .push(json!({"number":seasons.len()+1,"episodesCount":episodes.len(),"episodes":episodes}));
    for s in &mut seasons {
        s["releaseDate"] = json!(
            list(&s["episodes"])
                .iter()
                .find_map(|e| string(&e["releaseDate"]))
        );
    }
    Some(seasons)
}
fn wiki(v: &Value) -> Option<Row> {
    let field = |key: &str| string(&v[key]["value"]);
    let id = normalize_id(Wikidata, &json!(field("item")?.rsplit('/').next()?))?;
    let instances = field("instances")?;
    let kind = instances
        .split('|')
        .find_map(|s| match s.rsplit('/').next()? {
            "Q11424" | "Q506240" => Some(Movie),
            "Q5398426" | "Q1259759" | "Q15416" => Some(Series),
            _ => None,
        })?;
    let mut ids = ExternalIds::new();
    if let Some(imdb) = normalize_id(Imdb, &v["imdb"]["value"]) {
        ids.insert(Imdb, imdb);
    }
    let url = ids
        .get(&Imdb)
        .map(|id| format!("https://www.imdb.com/title/{id}/"))
        .unwrap_or_else(|| format!("https://www.wikidata.org/wiki/{id}"));
    let mut r = Row::new(
        Wiki,
        kind,
        &id,
        field("requestedLabel").or_else(|| field("englishLabel"))?,
        ids,
        url,
    );
    if r.candidate.ids.is_empty() {
        r.confidence = 0.65
    }
    r.candidate.original_title = field("originalTitle");
    r.date(field("releaseDate"));
    r.fields.description = field("requestedDescription").or_else(|| field("englishDescription"));
    r.fields.poster = image(&v["image"]["value"]);
    Some(r)
}
impl<F, R> MetadataClient<F>
where
    F: FnMut(IdentityRequest) -> R,
    R: Future<Output = Result<Vec<u8>, Error>>,
{
    async fn wiki_rows(
        &mut self,
        title: Option<&str>,
        imdb: Option<&str>,
    ) -> Result<Vec<Row>, Error> {
        let mut selected = vec![];
        let selector = if let Some(id) = imdb {
            format!("?item wdt:P345 \"{id}\".")
        } else {
            let params = json!({
                "action":"wbsearchentities","format":"json","type":"item",
                "language":"ru","uselang":"ru","search":title,"limit":8
            });
            let data = self
                .get(Wiki, "https://www.wikidata.org/w/api.php", params)
                .await?;
            let query = normalize_title(title.unwrap_or(""));
            let mut matches: Vec<_> = array(Wiki, &data["search"])?
                .iter()
                .filter(|v| {
                    [&v["label"], &v["match"]["text"]]
                        .iter()
                        .filter_map(|s| string(s))
                        .map(|s| normalize_title(&s))
                        .any(|s| !s.is_empty() && (s.contains(&query) || query.contains(&s)))
                })
                .filter_map(|v| {
                    let id = normalize_id(Wikidata, &v["id"])?;
                    let summary = normalize_title(v["description"].as_str().unwrap_or(""));
                    let has = |words: &[&str]| words.iter().any(|w| summary.contains(w));
                    if has(&[
                        "episode",
                        "season",
                        "film series",
                        "franchise",
                        "эпизод",
                        "сезон",
                        "франшиз",
                    ]) {
                        return None;
                    }
                    Some((!has(&["film", "movie", "series", "фильм", "сериал"]), id))
                })
                .collect();
            matches.sort_by_key(|(unknown, _)| *unknown);
            selected = matches.into_iter().take(3).map(|(_, id)| id).collect();
            if selected.is_empty() {
                return Ok(vec![]);
            }
            format!("VALUES ?item {{ wd:{} }}", selected.join(" wd:"))
        };
        let query = include_str!("wiki.rq").replace("@selector", &selector);
        let data = self
            .get(
                Wiki,
                "https://query.wikidata.org/sparql",
                json!({"format":"json","query":query}),
            )
            .await?;
        let bindings = array(Wiki, &data["results"]["bindings"])?;
        Ok(bindings
            .iter()
            .filter(|v| {
                imdb.is_some()
                    || selected.iter().any(|id| {
                        v["item"]["value"]
                            .as_str()
                            .and_then(|s| s.rsplit('/').next())
                            == Some(id)
                    })
            })
            .filter_map(wiki)
            .collect())
    }
    async fn official_details(&mut self, kind: MediaType, id: &str) -> Result<Option<Row>, Error> {
        let data = self
            .get(
                Official,
                &format!("{API}/{}/{id}", path(kind)),
                json!({"language":"ru-RU","append_to_response":"external_ids,alternative_titles"}),
            )
            .await?;
        Ok(official(&data, kind).filter(|r| r.candidate.ids[&Tmdb] == id))
    }
    pub(super) async fn catalog_details(
        &mut self,
        p: MetadataProvider,
        kind: MediaType,
        ids: &ExternalIds,
    ) -> Result<Option<Row>, Error> {
        let imdb = ids.get(&Imdb);
        let matches_tmdb = |row: &Row| {
            [Tmdb, Imdb].iter().all(|k| {
                ids.get(k)
                    .is_none_or(|v| row.candidate.ids.get(k) == Some(v))
            })
        };
        match p {
            Official => {
                let id = if let Some(id) = ids.get(&Tmdb) {
                    id.clone()
                } else {
                    let data = self
                        .get(
                            p,
                            &format!("{API}/find/{}", ids[&Imdb]),
                            json!({"external_source":"imdb_id","language":"ru-RU"}),
                        )
                        .await?;
                    let [hit] = list(
                        &data[if kind == Movie {
                            "movie_results"
                        } else {
                            "tv_results"
                        }],
                    ) else {
                        return Ok(None);
                    };
                    normalize_id(Tmdb, &hit["id"]).ok_or_else(|| p.invalid())?
                };
                Ok(self.official_details(kind, &id).await?.filter(matches_tmdb))
            }
            Addon | Cinemeta => {
                let id = imdb
                    .cloned()
                    .unwrap_or_else(|| format!("tmdb:{}", ids[&Tmdb]));
                let path = format!("/meta/{}/{}.json", typ(kind), encode(&id));
                let host = if p == Addon {
                    "https://tmdb.stremio.ru/ru-RU"
                } else {
                    CINEMA
                };
                let data = self.get(p, &format!("{host}{path}"), Value::Null).await?;
                let Some(mut row) = addon(p, &data["meta"], kind) else {
                    return Ok(None);
                };
                if p == Addon && (!matches_tmdb(&row) || data["meta"]["type"] != typ(kind)) {
                    return Ok(None);
                }
                if p == Addon && (row.fields.description.is_none() || row.fields.genres.is_empty())
                {
                    let fallback = optional(
                        self.get(p, &format!("{ADDON}/en-US{path}"), Value::Null)
                            .await,
                    )?;
                    if let Some(other) = addon(p, &fallback["meta"], kind)
                        && other.candidate.id == row.candidate.id
                    {
                        row.fields.description =
                            row.fields.description.or(other.fields.description);
                        if row.fields.genres.is_empty() {
                            row.fields.genres = other.fields.genres
                        }
                    }
                }
                Ok(Some(row))
            }
            Maze => {
                let data = self
                    .get(p, &format!("{MAZE}/lookup/shows"), json!({"imdb":imdb}))
                    .await?;
                let Some(mut r) = maze(&data) else {
                    return Ok(None);
                };
                let eps = optional(
                    self.get(
                        p,
                        &format!("{MAZE}/shows/{}/episodes", data["id"]),
                        Value::Null,
                    )
                    .await,
                )?;
                if let Some(seasons) = maze_seasons(&eps) {
                    r.fields.seasons_count = Some(seasons.len() as u32);
                    r.fields.episodes_count = Some(
                        seasons
                            .iter()
                            .filter_map(|s| number(&s["episodesCount"]))
                            .sum(),
                    );
                    r.fields.seasons = seasons;
                }
                Ok(Some(r))
            }
            Wiki => Ok(self
                .wiki_rows(None, imdb.map(String::as_str))
                .await?
                .into_iter()
                .find(|r| r.candidate.r#type == kind)),
            _ => unreachable!(),
        }
    }
    pub(super) async fn catalog_search(
        &mut self,
        p: MetadataProvider,
        kind: MediaType,
        q: &SearchQuery,
        target: usize,
    ) -> Result<Vec<Row>, Error> {
        let mut rows = vec![];
        if p == Maze {
            let data = self
                .get(p, &format!("{MAZE}/search/shows"), json!({"q":q.title}))
                .await?;
            for v in array(p, &data)? {
                let Some(mut r) = maze(&v["show"]) else {
                    continue;
                };
                if q.year.is_some() && q.year != r.candidate.year {
                    continue;
                }
                r.confidence = v["score"].as_f64().unwrap_or(0.5).clamp(0., 0.9);
                let title = normalize_title(&r.candidate.title);
                if rows.is_empty()
                    && !normalize_title(q.title.as_deref().unwrap_or(""))
                        .split_whitespace()
                        .any(|word| title.split_whitespace().any(|s| s == word))
                {
                    let aliases = optional(
                        self.get(
                            p,
                            &format!("{MAZE}/shows/{}/akas", v["show"]["id"]),
                            Value::Null,
                        )
                        .await,
                    )?;
                    for a in list(&aliases).iter().take(30) {
                        r.alias(&a["name"])
                    }
                }
                rows.push(r);
                if rows.len() == target {
                    break;
                }
            }
            return Ok(rows);
        }
        if p == Wiki {
            return Ok(self
                .wiki_rows(q.title.as_deref(), None)
                .await?
                .into_iter()
                .filter(|r| q.r#type.is_none_or(|t| t == r.candidate.r#type))
                .collect());
        }
        if p == Official {
            let text = q.title.is_some();
            let mode = if text { "search" } else { "discover" };
            let genre = q.genre.as_ref().and_then(|g| genre_id(kind, g));
            if !text && q.genre.is_some() && genre.is_none() {
                return Ok(rows);
            }
            for page in 1..=if text { 1 } else { target.div_ceil(20) } {
                let mut vars =
                    json!({"language":"ru-RU","page":page,"include_adult":false,"query":q.title});
                vars[if kind == Movie {
                    "primary_release_year"
                } else if text {
                    "year"
                } else {
                    "first_air_date_year"
                }] = json!(q.year);
                if !text {
                    vars["sort_by"] = json!("popularity.desc");
                    vars["with_genres"] = json!(genre);
                    vars["vote_average.gte"] = json!(q.minimum_rating)
                }
                let data = self
                    .get(p, &format!("{API}/{mode}/{}", path(kind)), vars)
                    .await?;
                for v in array(p, &data["results"])?.iter().take(if text {
                    target.min(10)
                } else {
                    target - rows.len()
                }) {
                    let row = if text {
                        let Some(id) = normalize_id(Tmdb, &v["id"]) else {
                            continue;
                        };
                        self.official_details(kind, &id).await?
                    } else {
                        official(v, kind)
                    };
                    if let Some(mut r) = row
                        && r.candidate.year.is_some()
                        && r.fields.poster.is_some()
                    {
                        if !text {
                            r.fields.genres.extend(q.genre.clone())
                        }
                        rows.push(r)
                    }
                }
            }
            return Ok(rows);
        }
        let size = if p == Addon { 20 } else { 50 };
        let host = if p == Addon {
            "https://tmdb.stremio.ru/ru-RU"
        } else {
            CINEMA
        };
        let mut extras = vec![];
        let catalog = if let Some(title) = &q.title {
            extras.push(format!("search={}", encode(title)));
            if p == Addon { "tmdb.search" } else { "top" }
        } else if let Some(year) = q.year
            && (p == Cinemeta || q.genre.is_none())
        {
            extras.push(format!("genre={year}"));
            if p == Addon { "tmdb.year" } else { "year" }
        } else if p == Addon {
            "tmdb.top"
        } else if q.minimum_rating.is_some() {
            "imdbRating"
        } else {
            "top"
        };
        if let Some(g) = &q.genre
            && catalog != "year"
            && catalog != "tmdb.search"
        {
            let name = if p == Addon {
                match genre_key(g).as_str() {
                    "war" => "военный".into(),
                    "animation" => "мультфильм".into(),
                    _ => local_genre(g).to_lowercase(),
                }
            } else {
                g.clone()
            };
            extras.push(format!("genre={}", encode(&name)))
        }
        let mut seen = std::collections::BTreeSet::new();
        for page in 0..250usize.div_ceil(size) {
            let before = seen.len();
            let mut params = extras.clone();
            if page != 0 {
                params.push(format!("skip={}", page * size))
            }
            let suffix = if params.is_empty() {
                String::new()
            } else {
                format!("/{}", params.join("&"))
            };
            let data = self
                .get(
                    p,
                    &format!("{host}/catalog/{}/{catalog}{suffix}.json", typ(kind)),
                    Value::Null,
                )
                .await?;
            let items = array(p, &data["metas"])?;
            for v in items {
                let Some(mut r) = addon(p, v, kind) else {
                    continue;
                };
                if !seen.insert(r.candidate.id.clone()) {
                    continue;
                }
                if p == Cinemeta
                    && seen.len() <= 5
                    && (q.year.is_some() || q.minimum_rating.is_some())
                    && (r.fields.ratings.is_empty()
                        || r.fields.description.is_none()
                        || r.fields.genres.is_empty())
                    && let Some(details) =
                        optional(self.catalog_details(p, kind, &r.candidate.ids).await)?
                    && r.candidate.id == details.candidate.id
                {
                    r = details
                }
                if p == Cinemeta && catalog != "year" {
                    r.fields.genres.extend(q.genre.clone())
                }
                if q.matches(&r.candidate, &r.fields) {
                    rows.push(r)
                }
                if rows.len() == target {
                    return Ok(rows);
                }
            }
            if seen.len() == before || (p == Addon || q.title.is_some()) && items.len() < size {
                break;
            }
        }
        Ok(rows)
    }
}
