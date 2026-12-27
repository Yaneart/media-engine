use super::*;
#[derive(Debug, Clone, Serialize)]
pub struct Rating {
    pub source: &'static str,
    pub value: f64,
    pub max: f64,
    pub votes: Option<u64>,
}
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Fields {
    pub description: Option<String>,
    pub short_description: Option<String>,
    pub release_date: Option<String>,
    pub poster: Option<String>,
    pub backdrop: Option<String>,
    pub genres: Vec<String>,
    pub ratings: Vec<Rating>,
    pub status: Option<&'static str>,
    pub runtime_minutes: Option<u32>,
    pub countries: Vec<String>,
    pub languages: Vec<String>,
    pub persons: Vec<Value>,
    pub seasons: Vec<Value>,
    pub seasons_count: Option<u32>,
    pub episodes_count: Option<u32>,
    pub anime_kind: Option<String>,
    pub released_on: Option<String>,
    pub age_rating: Option<String>,
}
#[derive(Debug, Clone, Serialize)]
pub struct Metadata {
    #[serde(flatten)]
    pub item: Candidate,
    #[serde(flatten)]
    pub fields: Fields,
    pub sources: Vec<Source>,
    pub origins: Value,
}
impl Metadata {
    /// Anime adapters return consecutive episode and absolute numbers.
    /// Avoid materializing an array controlled by an upstream count.
    pub fn anime_episodes(&self) -> std::ops::RangeInclusive<u32> {
        let numbered = self.item.r#type == Anime
            && self
                .sources
                .iter()
                .any(|s| s.provider == Graphql.name() || s.provider == Shiki.name());
        1..=if numbered {
            self.fields.episodes_count.unwrap_or(0)
        } else {
            0
        }
    }
}
pub(super) struct Row {
    pub candidate: Candidate,
    pub source_ids: Option<ExternalIds>,
    pub fields: Fields,
    pub url: String,
    pub confidence: f64,
}
impl Row {
    pub fn new(
        p: MetadataProvider,
        kind: MediaType,
        id: &str,
        title: String,
        ids: ExternalIds,
        url: String,
    ) -> Self {
        let typ = scalar(&json!(kind));
        let id = if p == Shiki {
            format!("shikimori:anime:{id}")
        } else {
            format!("{}-{typ}-{id}", p.name())
        };
        Self {
            source_ids: None,
            candidate: Candidate {
                provider: p.name().into(),
                id,
                r#type: kind,
                title,
                original_title: None,
                alternative_titles: vec![],
                year: None,
                ids,
            },
            fields: Fields::default(),
            url,
            confidence: match p {
                Ani | Shiki => 1.,
                Cinemeta => 0.95,
                Wiki => 0.8,
                _ => 0.5,
            },
        }
    }
    pub fn date(&mut self, date: Option<String>) {
        self.candidate.year = date
            .as_ref()
            .and_then(|d| d.get(..4)?.parse().ok())
            .filter(|y| *y > 0);
        self.fields.release_date = date
            .filter(|d| d.len() >= 10)
            .and_then(|d| d.get(..10).map(String::from));
    }
    pub fn alias(&mut self, v: &Value) {
        if let Some(s) = string(v)
            && s != self.candidate.title
            && !self.candidate.alternative_titles.contains(&s)
        {
            self.candidate.alternative_titles.push(s)
        }
    }
    pub fn rating(&mut self, source: &'static str, v: &Value, votes: Option<u64>) {
        let max = if source == "aniList" { 100. } else { 10. };
        if let Ok(value) = scalar(v).parse::<f64>()
            && value > 0.
            && value <= max
        {
            self.fields.ratings.push(Rating {
                source,
                value,
                max,
                votes,
            })
        }
    }
    pub fn source(&self) -> Source {
        Source {
            provider: self.candidate.provider.clone(),
            ids: self
                .source_ids
                .clone()
                .unwrap_or_else(|| self.candidate.ids.clone()),
            url: self.url.clone(),
        }
    }
}
pub(super) fn assemble(group: Merged<'_>, rows: &[Row], candidates: &[Candidate]) -> Metadata {
    let mut result = Metadata {
        item: group.item,
        fields: Fields::default(),
        sources: vec![],
        origins: json!(group.origins),
    };
    let fields = &mut result.fields;
    for member in group.members {
        let row = &rows[candidates
            .iter()
            .position(|c| std::ptr::eq(c, member))
            .unwrap()];
        let source = row.source();
        for k in member.ids.keys() {
            let key = scalar(&json!(k));
            if !source.ids.contains_key(k) && result.origins["ids"][&key] == member.provider {
                result.origins["ids"].as_object_mut().unwrap().remove(&key);
            }
        }
        result.sources.push(source);
        let v = &row.fields;
        macro_rules! select {
            ($($name:ident),*) => {
                $(if fields.$name.is_none() && v.$name.is_some() {
                    fields.$name = v.$name.clone();
                    result.origins[stringify!($name)] = json!(member.provider);
                })*
            }
        }
        let text_quality = |s: &String| {
            (
                s.chars().any(|c| matches!(c, 'А'..='я' | 'ё' | 'Ё')),
                s.chars().count(),
            )
        };
        if v.description.as_ref().map(text_quality) > fields.description.as_ref().map(text_quality)
        {
            fields.description.clone_from(&v.description);
            result.origins["description"] = json!(member.provider);
        }
        if member.provider == Ani.name() && v.poster.is_some() {
            fields.poster.clone_from(&v.poster);
            result.origins["poster"] = json!(member.provider);
        }
        select!(
            short_description,
            release_date,
            poster,
            backdrop,
            status,
            runtime_minutes,
            seasons_count,
            episodes_count,
            anime_kind,
            released_on,
            age_rating
        );
        if fields.seasons.is_empty() {
            fields.seasons.clone_from(&v.seasons)
        }
        if fields.persons.is_empty() {
            fields.persons.clone_from(&v.persons)
        }
        if fields.countries.is_empty() {
            fields.countries.clone_from(&v.countries)
        }
        if fields.languages.is_empty() {
            fields.languages.clone_from(&v.languages)
        }
        for genre in &v.genres {
            if !fields
                .genres
                .iter()
                .any(|g| genre_key(g) == genre_key(genre))
            {
                fields.genres.push(local_genre(genre))
            }
        }
        for rating in &v.ratings {
            if !fields.ratings.iter().any(|r| r.source == rating.source) {
                fields.ratings.push(rating.clone())
            }
        }
    }
    result
}
pub(super) fn status(v: &Value) -> Option<&'static str> {
    Some(match v.as_str()?.to_lowercase().as_str() {
        "anons" | "not_yet_released" | "planned" | "upcoming" => "announced",
        "returning series" | "running" | "ongoing" | "releasing" => "ongoing",
        "finished" | "ended" => "ended",
        "in production" => "in_production",
        "released" => "released",
        "canceled" | "cancelled" => "canceled",
        _ => return None,
    })
}
pub(super) fn genres(v: &Value) -> Vec<String> {
    list(v)
        .iter()
        .filter_map(|g| {
            string(&g["russian"])
                .or_else(|| string(&g["name"]))
                .or_else(|| string(g))
        })
        .collect()
}
pub(super) fn genre_key(name: &str) -> String {
    let normalized = name
        .to_lowercase()
        .replace(['-', '_'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    match normalized.as_str() {
        "боевик" => "action".into(),
        "боевики" => "action".into(),
        "приключения" => "adventure".into(),
        "мультфильм" => "animation".into(),
        "мультфильмы" => "animation".into(),
        "комедия" => "comedy".into(),
        "комедии" => "comedy".into(),
        "криминал" => "crime".into(),
        "документальный" => "documentary".into(),
        "драма" => "drama".into(),
        "драмы" => "drama".into(),
        "семейный" => "family".into(),
        "семейные" => "family".into(),
        "фэнтези" => "fantasy".into(),
        "история" => "history".into(),
        "исторический" => "history".into(),
        "ужасы" => "horror".into(),
        "музыка" => "music".into(),
        "детектив" => "mystery".into(),
        "мелодрама" => "romance".into(),
        "романтика" => "romance".into(),
        "фантастика" => "science fiction".into(),
        "триллер" => "thriller".into(),
        "военный" => "war".into(),
        "военные" => "war".into(),
        "вестерн" => "western".into(),
        _ => normalized,
    }
}
pub(super) fn local_genre(name: &str) -> String {
    match genre_key(name).as_str() {
        "action" => "Боевик".into(),
        "adventure" => "Приключения".into(),
        "animation" => "Мультфильмы".into(),
        "comedy" => "Комедия".into(),
        "crime" => "Криминал".into(),
        "documentary" => "Документальный".into(),
        "drama" => "Драма".into(),
        "family" => "Семейный".into(),
        "fantasy" => "Фэнтези".into(),
        "history" => "История".into(),
        "horror" => "Ужасы".into(),
        "music" => "Музыка".into(),
        "mystery" => "Детектив".into(),
        "romance" => "Мелодрама".into(),
        "science fiction" => "Фантастика".into(),
        "thriller" => "Триллер".into(),
        "war" => "Военные".into(),
        "western" => "Вестерн".into(),
        _ => name.into(),
    }
}
