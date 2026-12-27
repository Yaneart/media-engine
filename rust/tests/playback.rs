use media_engine::*;
use serde_json::{Value, json};
use std::{future::ready, process::Command};

fn offline()
-> MetadataClient<impl FnMut(IdentityRequest) -> std::future::Ready<Result<Vec<u8>, Error>>> {
    let mut m = MetadataClient::new(|_| -> std::future::Ready<Result<Vec<u8>, Error>> {
        panic!("unexpected metadata call")
    });
    m.identity_sources.clear();
    m.providers.clear();
    m
}
fn query(v: &Value) -> StreamQuery {
    serde_json::from_value(v.clone()).unwrap()
}

#[tokio::test]
#[ignore = "requires built TypeScript packages and Node 26"]
async fn two_completion_orders_match_typescript() {
    let out = Command::new("node")
        .current_dir("..")
        .args([
            "--permission",
            "--allow-fs-read=.",
            "scripts/rust-playback.mjs",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let reference: Value = serde_json::from_slice(&out.stdout).unwrap();
    let key = reference["key"].as_str().unwrap();
    let config = StreamingConfig {
        collaps: key.into(),
        alloha: key.into(),
        allow_public_embed_tokens: true,
        ..Default::default()
    };
    for c in reference["cases"].as_array().unwrap() {
        let client = Playback {
            config: &config,
            user_agent: "Test/1",
            anime_titles: None,
            clock: || 1700000000000,
            fetch: |r: StreamRequest| {
                let n = usize::from(r.url.path().contains("/video/"));
                let value = reference["payloads"][r.provider][n].clone();
                let delay = c["order"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .position(|v| v == r.provider)
                    .unwrap();
                async move {
                    if n == 0 {
                        for _ in 0..delay {
                            tokio::task::yield_now().await;
                        }
                    }
                    Ok(value)
                }
            },
        };
        let input = &reference["input"];
        let ordinary = client
            .availability(query(input), &mut offline())
            .await
            .unwrap();
        assert_eq!(ordinary, c["ordinary"]);
        let mut frames = vec![];
        client
            .progressively(query(input), &mut offline(), |v| frames.push(v))
            .await
            .unwrap();
        assert_eq!(Value::Array(frames), c["frames"]);
    }
}

#[tokio::test]
async fn unverified_cinema_id_and_invalid_release_never_reach_player() {
    let config = StreamingConfig::default();
    let client = Playback {
        config: &config,
        fetch: |_| -> std::future::Ready<Result<Value, Error>> { panic!("unexpected request") },
        clock: || 0,
        user_agent: "",
        anime_titles: None,
    };
    let mut input = json!({"type":"anime","ids":{"shikimori":"21","kinopoisk":"12"},"seasonNumber":1,"episodeNumber":1,"absoluteEpisodeNumber":1});
    let result = client
        .availability(query(&input), &mut offline())
        .await
        .unwrap();
    assert_eq!(result["query"]["ids"], json!({"shikimori":"21"}));
    assert_eq!(result["state"]["degradedBy"], json!(["identity"]));
    input["animeReleaseEpisode"] =
        json!({"releaseIndex":1,"releaseEpisodeNumber":1,"releaseEpisodeCounts":[2,2]});
    assert_eq!(
        client.availability(query(&input), &mut offline()).await,
        Err(Error::InvalidQuery)
    );
}

#[tokio::test]
async fn blank_keys_empty_catalog_and_all_failed() {
    let config = StreamingConfig {
        kodik: " ".into(),
        alloha: "private".into(),
        ..Default::default()
    };
    let q = || query(&json!({"type":"movie","ids":{"kinopoisk":"12"}}));
    let client = Playback {
        config: &config,
        fetch: |r: StreamRequest| {
            assert_eq!(r.provider, "videohub-streaming");
            ready(Ok(json!({"isSerial":false,"items":[]})))
        },
        clock: || 0,
        user_agent: "",
        anime_titles: None,
    };
    let mut frames = vec![];
    client
        .progressively(q(), &mut offline(), |f| frames.push(f))
        .await
        .unwrap();
    assert_eq!(frames.len(), 1);
    assert_eq!(frames[0]["availability"]["state"]["status"], "empty");
    let config = StreamingConfig {
        collaps: "key".into(),
        ..Default::default()
    };
    let client = Playback {
        config: &config,
        fetch: |r: StreamRequest| async move {
            if r.provider == "collaps-streaming" {
                tokio::task::yield_now().await
            }
            Ok(json!("invalid"))
        },
        clock: || 0,
        user_agent: "",
        anime_titles: None,
    };
    let e = client.availability(q(), &mut offline()).await.unwrap_err();
    let Error::Providers(errors) = &e else {
        panic!("missing failures")
    };
    assert_eq!(
        errors
            .iter()
            .map(|f| f.provider.as_str())
            .collect::<Vec<_>>(),
        ["collaps-streaming", "videohub-streaming"]
    );
    assert!(
        errors
            .iter()
            .all(|f| f.code == FailureCode::ProviderInvalidResponse)
    );
    assert_eq!(
        client
            .progressively(q(), &mut offline(), |_| panic!())
            .await,
        Err(e)
    );
}

#[tokio::test]
async fn verified_cinema_id_selects_a_release_local_video_with_canonical_coordinates() {
    let mut metadata = MetadataClient::new(|r: IdentityRequest| {
        assert!(r.url.ends_with("/animes/21/external_links"));
        ready(Ok(json!([{"entry_type":"Anime","entry_id":21,"kind":"kinopoisk","url":"https://kinopoisk.ru/series/43/"}]).to_string().into_bytes()))
    });
    metadata.identity_sources = vec![IdentitySource::Cinema];
    let config = StreamingConfig::default();
    let client = Playback {
        config: &config,
        user_agent: "Test/1",
        anime_titles: None,
        clock: || 0,
        fetch: |r: StreamRequest| {
            assert_eq!(r.provider, "videohub-streaming");
            ready(Ok(if r.url.path().ends_with("/playlist") {
                assert!(r.url.as_str().ends_with("id=43"));
                json!({"isSerial":true,"items":[{"season":1,"episode":1,"vkId":2}]})
            } else {
                assert!(r.url.path().ends_with("/video/2"));
                json!({"sources":{"mpegHighUrl":"https://cdn.test/2.mp4"}})
            }))
        },
    };
    let q = query(
        &json!({"type":"anime","ids":{"shikimori":"21"},"seasonNumber":2,"episodeNumber":1,"absoluteEpisodeNumber":3,"animeReleaseEpisode":{"releaseIndex":1,"releaseEpisodeNumber":1,"releaseEpisodeCounts":[2,1]}}),
    );
    let out = client.availability(q, &mut metadata).await.unwrap();
    assert_eq!(out["state"]["status"], "complete");
    assert_eq!(out["episodes"][0]["seasonNumber"], 2);
    assert_eq!(
        out["seasons"][0]["episodes"][0]["options"][0]["episode"]["absoluteEpisodeNumber"],
        3
    );
}
