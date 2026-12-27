use super::*;

const WIKI: &str = "https://www.wikidata.org/w/api.php";

async fn resolve_id<F: Future<Output = Result<Value, Error>>>(
    ctx: &Context<'_>,
    fetch: &impl Fn(StreamRequest) -> F,
) -> Result<Option<String>, Error> {
    let ids = &ctx.query["ids"];
    if let Some(id) = ids["kinopoisk"].as_str() {
        return Ok(Some(id.into()));
    }
    let Some(imdb) = ids["imdb"].as_str().filter(|s| {
        s.strip_prefix("tt")
            .is_some_and(|d| (7..=9).contains(&d.len()) && d.bytes().all(|b| b.is_ascii_digit()))
    }) else {
        return Ok(None);
    };
    let mut url = Url::parse(WIKI).unwrap();
    url.query_pairs_mut().extend_pairs([
        ("action", "query"),
        ("list", "search"),
        ("srsearch", &format!("haswbstatement:P345={imdb}")),
        ("srnamespace", "0"),
        ("srlimit", "2"),
        ("srprop", ""),
        ("format", "json"),
    ]);
    let search = fetch(ctx.get_json(url)).await?;
    let rows = search["query"]["search"]
        .as_array()
        .ok_or_else(|| ctx.invalid())?;
    let [row] = rows.as_slice() else {
        return Ok(None);
    };
    let entity = normalize_id(Namespace::Wikidata, &row["title"])
        .filter(|id| row["title"] == *id)
        .ok_or_else(|| ctx.invalid())?;
    let mut url = Url::parse(WIKI).unwrap();
    url.query_pairs_mut().extend_pairs([
        ("action", "wbgetclaims"),
        ("entity", &entity),
        ("property", "P2603"),
        ("format", "json"),
    ]);
    let claims = fetch(ctx.get_json(url)).await?;
    let claims = claims["claims"].as_object().ok_or_else(|| ctx.invalid())?;
    let Some(values) = claims.get("P2603") else {
        return Ok(None);
    };
    let mut values = values
        .as_array()
        .ok_or_else(|| ctx.invalid())?
        .iter()
        .map(|claim| claim["mainsnak"]["datavalue"]["value"].as_str());
    Ok(values
        .next()
        .flatten()
        .filter(|id| values.all(|v| v == Some(*id)))
        .map(str::to_owned))
}

pub(super) async fn lookup<F: Future<Output = Result<Value, Error>>>(
    ctx: &Context<'_>,
    fetch: &impl Fn(StreamRequest) -> F,
) -> Result<Value, Error> {
    let q = ctx.query;
    if !matches!(q["type"].as_str(), Some("anime" | "series"))
        || ["seasonNumber", "episodeNumber", "absoluteEpisodeNumber"]
            .iter()
            .any(|k| !q[*k].is_null())
    {
        return Ok(Value::Null);
    }
    let Some(id) = resolve_id(ctx, fetch).await?.filter(|s| {
        (1..=12).contains(&s.len()) && !s.starts_with('0') && s.bytes().all(|b| b.is_ascii_digit())
    }) else {
        return Ok(Value::Null);
    };
    let source = format!("https://aderom.net/api/{id}");
    let record = fetch(ctx.get(Url::parse(&source).unwrap())).await?;
    if record["error"] == "not found" {
        return Ok(Value::Null);
    }
    let title = record["title"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| ctx.invalid())?;
    let category = record["category"]
        .as_str()
        .ok_or_else(|| ctx.invalid())?
        .to_lowercase();
    let translations = record["translation"]
        .as_array()
        .ok_or_else(|| ctx.invalid())?;
    if record["kinopoisk_id"] != id
        && record["kinopoisk_id"]
            .as_u64()
            .map(|n| n.to_string())
            .as_ref()
            != Some(&id)
    {
        return Err(ctx.invalid());
    }
    if !category.contains(if q["type"] == "anime" {
        "аниме"
    } else {
        "сериал"
    }) || !translations
        .iter()
        .any(|t| t["name"].as_str().is_some_and(|s| !s.trim().is_empty()))
    {
        return Ok(Value::Null);
    }
    let embed = format!("https://gencit.info/tvb/{id}");
    let mut request = ctx.get(Url::parse(&embed).unwrap());
    request.optional_404 = true;
    request.response = StreamResponse::Status;
    if fetch(request).await?.is_null() {
        return Ok(Value::Null);
    }
    let year = record["year"]
        .as_u64()
        .or_else(|| record["year"].as_str()?.trim().parse().ok())
        .filter(|n| (1888..=2200).contains(n));
    let mut ids = q["ids"].clone();
    ids["kinopoisk"] = json!(id);
    let provider = ctx.provider;
    Ok(json!({
        "item":{"type":q["type"],"title":title,"year":year,"ids":ids},
        "options":[{"id":format!("{provider}:{id}"),"provider":provider,"player":{"kind":"embed","label":"Aderom","providerPlayerId":id},
            "access":{"url":embed},"availability":"available","sourceUrl":source}],
        "sourceProviders":[{"provider":provider,"url":source,"ids":ids}]
    }))
}
