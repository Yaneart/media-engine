use media_engine::*;
use serde_json::{Value, from_value, json};
use std::{future::ready, process::Command};
use url::Url;

fn failure(p: &str) -> Error {
    Error::Providers(vec![Failure {
        provider: p.into(),
        code: FailureCode::ProviderUnavailable,
        retryable: true,
        message: "offline".into(),
    }])
}
fn replay(v: &Value) -> Vec<u8> {
    serde_json::to_vec(v).unwrap()
}
fn media(v: &Value, details: bool) -> Value {
    let mut projection = json!({});
    for k in [
        "id",
        "type",
        "title",
        "originalTitle",
        "year",
        "ids",
        "description",
        "releaseDate",
    ] {
        projection[k] = v[k].clone()
    }
    for k in ["poster", "backdrop"] {
        projection[k] = v[k].get("url").unwrap_or(&v[k]).clone()
    }
    for k in ["genres", "ratings", "alternativeTitles"] {
        projection[k] = Value::Array(
            v[k].as_array()
                .into_iter()
                .flatten()
                .map(|e| match k {
                    "genres" => e.get("name").unwrap_or(e).clone(),
                    "ratings" => json!([
                        e["source"],
                        e["value"].as_f64(),
                        e["max"].as_f64(),
                        e["votes"]
                    ]),
                    _ => e.clone(),
                })
                .collect(),
        );
    }
    if details {
        for k in [
            "status",
            "animeKind",
            "episodesCount",
            "runtimeMinutes",
            "seasonsCount",
            "releasedOn",
            "ageRating",
        ] {
            projection[k] = v[k].clone()
        }
        for k in ["countries", "languages"] {
            projection[k] = v.get(k).cloned().unwrap_or(json!([]))
        }
        projection["persons"] = json!(
            v["persons"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|entry| {
                    let p = &entry["person"];
                    json!([
                        p["name"],
                        p["originalName"],
                        p["photo"].get("url").unwrap_or(&p["photo"]),
                        entry["roles"],
                        entry["characterName"]
                    ])
                })
                .collect::<Vec<_>>()
        );
        projection["seasons"] = json!(
            v["seasons"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|s| json!([
                    s["number"],
                    s["episodesCount"],
                    s["episodes"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|e| json!([e["episodeNumber"], e["absoluteNumber"]]))
                        .collect::<Vec<_>>()
                ]))
                .collect::<Vec<_>>()
        );
        projection["sources"] = v.get("sourceProviders").unwrap_or(&v["sources"]).clone();
    }
    projection
}
fn relations(v: &Value) -> Value {
    json!(
        v.as_array()
            .unwrap()
            .iter()
            .map(|r| {
                let i = &r["item"];
                json!([
                    r["kind"],
                    i["ids"],
                    i["title"],
                    i["originalTitle"],
                    i["year"],
                    i["animeKind"],
                    i["episodesCount"],
                    i["status"],
                    r["sources"]
                ])
            })
            .collect::<Vec<_>>()
    )
}
fn compare(case: &Value, actual: &Value) {
    let expected = &case["result"];
    match case["op"].as_str().unwrap() {
        "search" => {
            let items = |result: &Value| {
                result
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|v| media(v, false))
                    .collect::<Vec<_>>()
            };
            assert_eq!(items(actual), items(expected), "{}", case["name"])
        }
        "getDetails" => {
            if expected.is_null() {
                assert!(actual.is_null())
            } else {
                assert_eq!(
                    media(actual, true),
                    media(expected, true),
                    "{}",
                    case["name"]
                )
            }
        }
        _ => assert_eq!(relations(actual), relations(expected)),
    }
}
#[tokio::test]
#[ignore = "requires Node with built core/providers"]
async fn typescript() {
    let output = Command::new("node")
        .current_dir("..")
        .args([
            "--permission",
            "--allow-fs-read=.",
            "scripts/rust-metadata.mjs",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let suite: Value = serde_json::from_slice(&output.stdout).unwrap();
    for s in suite["seasons"].as_array().unwrap() {
        let counts = |i: usize| from_value::<Vec<u32>>(s[i].clone()).unwrap();
        assert_eq!(
            json!(map_anime_releases_to_canonical_seasons(
                &counts(0),
                &counts(1)
            )),
            s[2]
        );
    }
    for c in suite["cases"].as_array().unwrap() {
        let mut calls = vec![];
        let mut engine = MetadataClient::new(|req: IdentityRequest| {
            let url = Url::parse(&req.url).unwrap();
            let key = format!("{}{}", url.host_str().unwrap(), url.path());
            let body = c["changes"]
                .get(&key)
                .or_else(|| suite["bodies"].get(&key))
                .unwrap_or_else(|| panic!("{key}"));
            let mut params = json!({});
            for (k, v) in url.query_pairs() {
                params[k.as_ref()] = json!(v)
            }
            calls.push(json!({"key":key,"params":params,"variables":req.body.map(|v|v["variables"].clone())}));
            ready(if body == false {
                Err(failure(req.source))
            } else {
                Ok(replay(body))
            })
        });
        engine.identity_sources.clear();
        engine.providers = METADATA_PROVIDERS
            .into_iter()
            .filter(|p| {
                c["providers"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|v| v == p.name())
            })
            .collect();
        engine.tmdb_configured = c["configured"] == true;
        engine.shikimori_configured = engine.tmdb_configured;
        let q = &c["query"];
        let result = match c["op"].as_str().unwrap() {
            "search" => json!(engine.search(from_value(q.clone()).unwrap()).await.unwrap()),
            "getDetails" => {
                let response = engine
                    .details(from_value(q.clone()).unwrap())
                    .await
                    .unwrap();
                if let Some(m) = &response.data
                    && m.item.r#type == MediaType::Anime
                {
                    let episodes: Vec<_> = c["result"]["episodes"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|e| json!([e["episodeNumber"], e["absoluteNumber"]]))
                        .collect();
                    assert_eq!(
                        m.anime_episodes()
                            .map(|n| json!([n, n]))
                            .collect::<Vec<_>>(),
                        episodes
                    );
                    assert_eq!(json!(m.fields.release_date), c["result"]["airedOn"]);
                }
                json!(response)
            }
            _ => json!(
                engine
                    .related(from_value(q.clone()).unwrap())
                    .await
                    .unwrap()
            ),
        };
        assert_eq!(result["counts"], c["counts"], "{}", c["name"]);
        let mut expected = c["calls"].as_array().unwrap().clone();
        if c["name"] == "partial" {
            expected.dedup()
        } // TS retries 503, scheduling belongs to ME01-06.
        assert_eq!(expected.len(), calls.len(), "{}", c["name"]);
        // Providers may start concurrently in TS.
        calls.sort_by_key(|v| v["key"].as_str().unwrap().to_owned());
        expected.sort_by_key(|v| v["key"].as_str().unwrap().to_owned());
        for (a, b) in calls.iter_mut().zip(&mut expected) {
            assert_eq!(a["key"], b["key"]);
            assert_eq!(a["variables"], b["variables"]);
            b["params"].as_object_mut().unwrap().remove("api_key");
            if a["key"] == "query.wikidata.org/sparql" {
                for v in [a.clone(), b.clone()] {
                    assert!(v["params"]["query"].as_str().unwrap().contains(
                        if c["op"] == "search" {
                            "wd:Q10"
                        } else {
                            "tt1234567"
                        }
                    ))
                }
            } else {
                assert_eq!(a["params"], b["params"], "{}", c["name"])
            }
        }
        for k in ["requested", "successful"] {
            assert_eq!(result["providers"][k], c["meta"][k], "{}", c["name"])
        }
        let errors = |meta: &Value| {
            meta["failed"]
                .as_array()
                .unwrap()
                .iter()
                .map(|e| json!([e["provider"], e["code"], e["retryable"]]))
                .collect::<Vec<_>>()
        };
        assert_eq!(errors(&result["providers"]), errors(&c["meta"]));
        compare(c, &result["data"]);
    }
}
#[tokio::test]
async fn baseline() {
    let suite: Value = serde_json::from_str(include_str!("../../docs/rust-baseline.json")).unwrap();
    let mut engine = MetadataClient::new(|req: IdentityRequest| {
        let url = Url::parse(&req.url).unwrap();
        let key = format!("{}{}", url.host_str().unwrap(), url.path());
        ready(Ok(replay(&suite["responses"][key])))
    });
    engine.providers = vec![MetadataProvider::Shiki];
    engine.identity_sources.clear();
    let ops = &suite["operations"];
    let search = engine
        .search(from_value(ops[1]["input"].clone()).unwrap())
        .await
        .unwrap();
    let results = ops[1]["result"]["results"].as_array().unwrap();
    assert_eq!(search.data.len(), results.len());
    for (item, expected) in search.data.iter().zip(results) {
        assert_eq!(media(&json!(item), false), media(&expected["item"], false));
    }
    let details = engine
        .details(from_value(ops[2]["input"].clone()).unwrap())
        .await
        .unwrap();
    assert_eq!(
        media(&json!(details.data), true),
        media(&ops[2]["result"]["details"], true)
    );
    let related = engine
        .related(from_value(ops[3]["input"].clone()).unwrap())
        .await
        .unwrap();
    assert_eq!(json!(related.data), ops[3]["result"]["relations"]);

    let counts = |i: usize| from_value::<Vec<u32>>(ops[4]["input"][i].clone()).unwrap();
    assert_eq!(
        json!(map_anime_releases_to_canonical_seasons(
            &counts(0),
            &counts(1)
        )),
        ops[4]["result"]
    );
}

#[tokio::test]
async fn no_network_for_invalid_queries() {
    let mut client = MetadataClient::new(|_| ready(Err(Error::Cancelled)));
    for input in [
        json!({}),
        json!({"year":2025,"limit":101}),
        json!({"genre":"Drama","offset":1}),
        json!({"year":2025,"limit":1,"offset":250}),
        json!({"title":"Orbit","language":"de"}),
        json!({"minimumRating":11}),
    ] {
        assert_eq!(
            client.search(from_value(input).unwrap()).await.unwrap_err(),
            Error::InvalidQuery
        );
    }
    for ids in [
        json!({"imdb":"tt1234567?api_key=x"}),
        json!({"shikimori":"../1"}),
        json!({}),
    ] {
        assert_eq!(
            client
                .details(from_value(json!({"ids":ids})).unwrap())
                .await
                .unwrap_err(),
            Error::InvalidQuery
        );
    }
    assert_eq!(
        map_anime_releases_to_canonical_seasons(&[u32::MAX, 1], &[u32::MAX, 1]),
        None
    );
}

#[tokio::test]
async fn split_page_uses_stable_page_size() {
    let mut pages = vec![];
    let mut client = MetadataClient::new(|req: IdentityRequest| {
        let vars = &req.body.unwrap()["variables"];
        let page = vars["page"].as_u64().unwrap();
        pages.push((page, vars["limit"].as_u64().unwrap()));
        let start = (page - 1) * vars["limit"].as_u64().unwrap();
        let items:Vec<_>=(start+1..=start+50).map(|n|json!({"name":format!("Orbit {n}"),"id":n,"malId":n,"airedOn":{"year":2025},"poster":{"originalUrl":"https://img.test/p"}})).collect();
        ready(Ok(replay(&json!({"data":{"animes":items}}))))
    });
    client.shikimori_configured = true;
    let result = client
        .search(from_value(json!({"year":2025,"type":"anime","offset":50,"limit":2})).unwrap())
        .await
        .unwrap();
    assert_eq!(pages, [(1, 50), (2, 50)]);
    assert_eq!(
        result
            .data
            .iter()
            .map(|v| v.item.title.as_str())
            .collect::<Vec<_>>(),
        ["Orbit 51", "Orbit 52"]
    );
}

#[tokio::test]
async fn identity_additions_preserve_evidence() {
    let mut engine = MetadataClient::new(|req: IdentityRequest| {
        let v = match req.source {
            "shikimori-identity" => json!({"id":101,"myanimelist_id":101}),
            "shikimori" if req.body.is_some() => json!({"data":{"animes":[]}}),
            "shikimori" => json!([{"id":101,"name":"Orbit","aired_on":"2025-01-01"}]),
            _ => panic!("{}", req.source),
        };
        ready(Ok(replay(&v)))
    });
    engine.providers = vec![MetadataProvider::Shiki];
    engine.identity_sources = vec![IdentitySource::Shiki];
    let result = engine
        .search(from_value(json!({"type":"anime","title":"Orbit"})).unwrap())
        .await
        .unwrap();
    assert_eq!(result.data[0].item.ids[&Namespace::MyAnimeList], "101");
    assert!(
        !result.data[0].sources[0]
            .ids
            .contains_key(&Namespace::MyAnimeList)
    );
    assert!(result.data[0].origins["ids"].get("myAnimeList").is_none());
    assert!(result.identities[0].confirmed(Namespace::MyAnimeList));
}

#[tokio::test]
async fn malformed_partial_and_cancelled() {
    let mut client = MetadataClient::new(|req: IdentityRequest| {
        ready(if req.source == "shikimori-graphql" {
            Ok(replay(&json!({"data":{"animes":"invalid"}})))
        } else {
            Err(Error::Cancelled)
        })
    });
    client.shikimori_configured = true;
    let q = SearchQuery {
        title: Some("Orbit".into()),
        r#type: Some(MediaType::Anime),
        ..Default::default()
    };
    assert_eq!(
        client.search(q.clone()).await.unwrap_err(),
        Error::Cancelled
    );
    client.providers = vec![MetadataProvider::Graphql];
    assert!(
        matches!(client.search(q).await,Err(Error::Providers(e)) if e[0].code==FailureCode::ProviderInvalidResponse)
    );
    let mut client = MetadataClient::new(|_| {
        ready(Ok(replay(
            &json!({"errors":[{"message":"Rate limited","status":429}]}),
        )))
    });
    let result = client
        .related(
            from_value(json!({"type":"anime","language":"ru","limit":100,"ids":{"aniList":"22"}}))
                .unwrap(),
        )
        .await;
    assert!(
        matches!(result,Err(Error::Providers(e)) if e[0].code==FailureCode::ProviderRateLimited&&e[0].retryable)
    );
}

#[tokio::test]
async fn graphql_int_range_is_local_to_anilist() {
    let mut client = MetadataClient::new(|r: IdentityRequest| {
        assert_eq!(r.source, "shikimori");
        ready(Ok(replay(
            &json!([{"relation":"Sequel","anime":{"id":102,"name":"Orbit II"}}]),
        )))
    });
    let q=from_value(json!({"type":"anime","language":"ru","limit":100,"ids":{"shikimori":"101","myAnimeList":"3000000000"}})).unwrap();
    let result = client.related(q).await.unwrap();
    assert_eq!(result.data[0].item.title, "Orbit II");
    assert_eq!(result.providers.successful, ["shikimori"]);
    assert_eq!(result.providers.failed[0].provider, "anilist");
    assert_eq!(
        result.providers.failed[0].code,
        FailureCode::ProviderNotSupported
    );
}
