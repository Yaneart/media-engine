use media_engine::*;
use serde_json::{Value, from_value, json};
use std::{future::ready, process::Command};

#[tokio::test]
async fn baseline_anilist_one_post_same_evidence() {
    let baseline: Value =
        serde_json::from_str(include_str!("../../docs/rust-baseline.json")).unwrap();
    let op = &baseline["operations"][0];
    let mut calls = 0;
    assert_eq!(op["calls"][0], op["calls"][1]);
    let result = resolve_identity(
        MediaType::Anime,
        &op["input"][1],
        &[IdentitySource::Ani],
        |request| {
            calls += 1;
            assert_eq!(request.body.unwrap(), op["calls"][0]["body"]);
            assert_eq!(request.url, "https://graphql.anilist.co/");
            ready(Ok(serde_json::to_vec(
                &baseline["responses"]["graphql.anilist.co/"],
            )
            .unwrap()))
        },
    )
    .await
    .unwrap();
    assert_eq!(calls, 1);
    assert_eq!(json!(result), op["result"]);
}

#[tokio::test]
async fn normalize_before_routing() {
    let ids = json!({
        "tvdb":"0009","tmdb":"0","imdb":"TT1234567","worldArt":3,
        "aniList":"2147483648","myAnimeList":1.1,"unknown":true,
        "wikidata":"q5","shikimori":"8/9"
    });
    let r = resolve_identity(
        MediaType::Anime,
        &ids,
        &[IdentitySource::Ani],
        |_| -> std::future::Ready<_> { panic!() },
    )
    .await
    .unwrap();
    assert_eq!(
        json!(r.ids),
        json!({"tvdb":"9","imdb":"tt1234567","worldArt":"3","aniList":"2147483648","wikidata":"Q5"})
    );
    assert_eq!(r.diagnostics.len(), 4);
    assert!(unique_identity(&[r]).is_none());
}

#[tokio::test]
async fn ambiguous_anchor_cannot_confirm_descendants() {
    let r = resolve_identity(
        MediaType::Anime,
        &json!({"shikimori":"101"}),
        &IDENTITY_SOURCES,
        |req| {
            let response = match req.source {
                "shikimori-identity" => json!({"id":101,"myanimelist_id":101}),
                "shikimori-cinema-identity" => json!([{
                    "entry_type":"Anime", "entry_id":101,
                    "kind":"kinopoisk", "url":"https://kinopoisk.ru/film/8"
                }]),
                "anilist-identity" => json!({"data":{"Media":{"id":202,"idMal":101}}}),
                "aderom-identity" => {
                    json!({"kinopoisk_id":8,"category":"Аниме","myanimelist_id":102})
                }
                "wikidata-identity" => json!({}),
                _ => panic!(),
            };
            ready(Ok(response.to_string().into_bytes()))
        },
    )
    .await
    .unwrap();
    assert_eq!(json!(r.ids), json!({"shikimori":"101","kinopoisk":"8"}));
    assert!(!r.confirmed(Namespace::AniList));
    assert!(r.confirmed(Namespace::Kinopoisk));
    assert_eq!(
        r.diagnostics,
        vec![Diagnostic::AmbiguousId {
            namespace: Namespace::MyAnimeList
        }]
    );
}

#[tokio::test]
async fn initial_id_is_not_external_confirmation() {
    let ids = json!({"kinopoisk":99});
    let result = resolve_identity(MediaType::Anime, &ids, &IDENTITY_SOURCES, |_| {
        ready(Ok(br#"{"kinopoisk_id":99,"category":"movie"}"#.to_vec()))
    })
    .await
    .unwrap();
    assert!(!result.confirmed(Namespace::Kinopoisk));
    assert_eq!(
        resolve_identity(MediaType::Series, &ids, &IDENTITY_SOURCES, |_| ready(Err(
            Error::Cancelled
        )))
        .await
        .unwrap_err(),
        Error::Cancelled
    );
}

#[test]
fn title_bridge_cannot_hide_conflicts() {
    let entries: Vec<Candidate> = from_value(json!([
        {"id":"a","provider":"tmdb","type":"movie","title":"Café","year":2020,"ids":{"tmdb":"1"}},
        {"id":"b","provider":"cinemeta","type":"movie","title":"Cafe","year":2020},
        {"id":"c","provider":"tmdb","type":"movie","title":"Cafe","year":2020,"ids":{"tmdb":"2"}}
    ]))
    .unwrap();
    let groups = merge_search(&entries, &MergeQuery::default(), &mut vec![]);
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0].members.len(), 2);
    assert_eq!(groups[1].item.id, "c");
}

#[tokio::test]
#[ignore = "requires Node 26 and built core/providers"]
async fn typescript_reference() {
    let output = Command::new("node")
        .current_dir("..")
        .args([
            "--permission",
            "--allow-fs-read=.",
            "scripts/rust-identity.mjs",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let reference: Value = serde_json::from_slice(&output.stdout).unwrap();
    for case in reference["resolutions"].as_array().unwrap() {
        let sources: Vec<_> = case["enabled"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| IDENTITY_SOURCES[v.as_u64().unwrap() as usize])
            .collect();
        let calls = case["calls"].as_array().unwrap();
        let mut seen = vec![];
        let result = resolve_identity(
            from_value(case["type"].clone()).unwrap(),
            &case["ids"],
            &sources,
            |req| {
                let call = calls
                    .iter()
                    .find(|c| c["url"] == req.url && c["body"] == json!(req.body))
                    .unwrap_or_else(|| panic!("{req:?}"));
                seen.push(call);
                ready(if call["response"].is_null() {
                    Err(Error::Providers(vec![]))
                } else {
                    Ok(serde_json::to_vec(&call["response"]).unwrap())
                })
            },
        )
        .await
        .unwrap();
        if case["scenario"] == "revoked-anchor" {
            assert_eq!(case["result"]["ids"]["aniList"], "202");
            assert_eq!(
                json!(result.ids),
                json!({"shikimori":"101","kinopoisk":"99"})
            );
            assert!(!result.confirmed(Namespace::AniList));
            assert!(seen.iter().all(|c| c["body"]["variables"]["id"].is_null()));
            continue;
        }
        assert!(calls.iter().all(|c| seen.contains(&c)));
        for call in &seen {
            if !call["response"].is_null() {
                assert_eq!(seen.iter().filter(|other| *other == call).count(), 1);
            }
        }
        let mut expected = case["result"].clone();
        expected["diagnostics"].as_array_mut().unwrap().dedup();
        let mut actual = json!(result);
        actual["diagnostics"].as_array_mut().unwrap().dedup();
        assert_eq!(actual, expected);
    }
    for case in reference["merges"].as_array().unwrap() {
        let entries: Vec<Candidate> = from_value(case["entries"].clone()).unwrap();
        let q = from_value(case["query"].clone()).unwrap();
        let mut warnings = vec![];
        let rows = if case["details"] == true {
            merge_details(&entries, &q, &mut warnings)
                .into_iter()
                .collect()
        } else {
            merge_search(&entries, &q, &mut warnings)
        };
        if case["scenario"] == "duplicate-vote" {
            assert_eq!(case["result"][0]["title"], "Полёт");
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].item.title, "Орбита");
            assert_eq!(rows[0].origins.title, "tmdb");
            assert_eq!(rows[0].item.alternative_titles, ["Órbit!", "Полёт"]);
            assert_eq!(rows[0].origins.alternative_titles, ["tmdb", "cinemeta"]);
            continue;
        }
        if case["scenario"] == "title-bridge" {
            assert_eq!(
                case["result"][0]["providers"],
                json!(["tmdb", "tmdb", "tmdb"])
            );
            assert!(warnings.is_empty());
            assert_eq!(rows.len(), 2);
            assert_eq!(rows[1].item.ids[&Namespace::Tmdb], "43");
            continue;
        }
        assert_eq!(rows.len(), case["result"].as_array().unwrap().len());
        for row in rows {
            let mut actual = json!(row.item);
            actual.as_object_mut().unwrap().remove("provider");
            actual["providers"] =
                json!(row.members.iter().map(|m| &m.provider).collect::<Vec<_>>());
            let expected = case["result"]
                .as_array()
                .unwrap()
                .iter()
                .find(|v| v["id"] == row.item.id)
                .unwrap();
            assert_eq!(&actual, expected);
            if row.item.id == "wiki" {
                assert_eq!(row.origins.title, "wikidata");
                assert_eq!(row.origins.year, Some("wikidata"));
            }
            if row.members.len() == 2 && row.item.r#type == MediaType::Anime {
                assert_eq!(row.origins.year, Some("tmdb"));
                assert_eq!(row.origins.r#type, Some("shikimori"));
                assert_eq!(row.origins.ids[&Namespace::Shikimori], "shikimori");
                assert_eq!(
                    row.origins.title,
                    if q.title.is_some() {
                        "tmdb"
                    } else {
                        "shikimori"
                    }
                );
            }
        }
        assert_eq!(
            json!(
                warnings
                    .iter()
                    .map(|w| json!({"code":w.code,"provider":w.provider}))
                    .collect::<Vec<_>>()
            ),
            case["warnings"]
        );
    }
}

#[tokio::test]
async fn graphql_failure_is_retryable_after_expansion() {
    let mut variables = vec![];
    let result = resolve_identity(
        MediaType::Anime,
        &json!({"myAnimeList":101}),
        &[IdentitySource::Ani, IdentitySource::Shiki],
        |request| {
            let data = if let Some(body) = request.body {
                variables.push(body["variables"].clone());
                if variables.len() == 1 {
                    json!({"errors":[{"message":"temporary"}]})
                } else {
                    json!({"data":{"Media":{"id":202,"idMal":101}}})
                }
            } else {
                json!({"id":101,"myanimelist_id":101})
            };
            ready(Ok(data.to_string().into_bytes()))
        },
    )
    .await
    .unwrap();
    assert_eq!(
        variables,
        [
            json!({"idMal":101}),
            json!({"idMal":101}),
            json!({"id":202})
        ]
    );
    assert!(result.confirmed(Namespace::AniList));
    assert_eq!(
        result.diagnostics,
        [Diagnostic::SourceError {
            source: "anilist-identity"
        }]
    );
}
