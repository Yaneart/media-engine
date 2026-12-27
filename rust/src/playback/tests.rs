use super::*;
use std::{process::Command, sync::Mutex};

#[tokio::test]
#[ignore = "requires built TypeScript packages and Node 26"]
async fn adapters() {
    for (group, func) in [
        ("direct", "directCases"),
        ("embeds", "embedCases"),
        ("anime", "animeCases"),
    ] {
        let script = format!(
            "import {{ {func} }} from './scripts/rust-{group}.mjs'; console.log(JSON.stringify(await {func}()))"
        );
        let out = Command::new("node")
            .current_dir("..")
            .args([
                "--permission",
                "--allow-fs-read=.",
                "--input-type=module",
                "-e",
                &script,
            ])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let cases: Value = serde_json::from_slice(&out.stdout).unwrap();
        let cases = cases.as_array().unwrap();
        assert_eq!(
            cases.len(),
            match group {
                "direct" => 15,
                "embeds" => 40,
                _ => 22,
            }
        );
        for (index, c) in cases.iter().enumerate() {
            let name = c["provider"].as_str().unwrap();
            let provider = STREAM_PROVIDERS
                .iter()
                .copied()
                .find(|&v| v == name)
                .unwrap();
            eprintln!("{group} {index} {provider}");
            let partials = Mutex::new(vec![]);
            let titles =
                serde_json::from_value::<Option<Vec<String>>>(c["titles"].clone()).unwrap();
            let ctx = Context {
                provider,
                query: &c["query"],
                key: c["key"].as_str().unwrap_or(""),
                user_agent: c["userAgent"].as_str().unwrap_or("Test/1"),
                filmix_device: c["filmixDevice"].as_str().unwrap_or("0123456789abcdef"),
                filmix_base: c["filmixBase"].as_str(),
                titles: titles.as_deref(),
                video: None,
                now_ms: c["nowMs"].as_i64().unwrap_or(1700000000000),
                partial: &|mut v| {
                    strip_null(&mut v);
                    partials.lock().unwrap().push(v)
                },
            };
            let requests = Mutex::new(vec![]);
            let result = ctx
                .lookup(&|req| {
                    let mut urls = requests.lock().unwrap();
                    let n = urls.len();
                    urls.push(req.url.to_string());
                    std::future::ready(Ok(c["responses"]
                        .get(n)
                        .unwrap_or_else(|| panic!("unexpected request {urls:?}"))
                        .clone()))
                })
                .await;
            let urls = requests.into_inner().unwrap();
            let count = c["rustRequestCount"]
                .as_u64()
                .map_or(c["responses"].as_array().unwrap().len(), |n| n as usize);
            if !c["requests"].is_null() {
                assert_eq!(
                    json!(urls),
                    json!(&c["requests"].as_array().unwrap()[..count])
                )
            }
            assert_eq!(urls.len(), count);
            fn clean(mut v: Value) -> Value {
                if let Some(obj) = v.as_object_mut() {
                    obj.remove("query");
                    obj.remove("checkedAt");
                }
                strip_null(&mut v);
                v
            }
            if let Some(code) = c["expectedCode"].as_str() {
                let Err(Error::Providers(errors)) = result else {
                    panic!("expected {code}, got {result:?}")
                };
                assert_eq!(json!(errors[0].code), code);
                continue;
            }
            let actual = result.unwrap();
            assert_eq!(
                actual,
                clean(c.get("rustExpected").unwrap_or(&c["expected"]).clone())
            );
            if let Some(expected) = c["partials"].as_array() {
                assert_eq!(
                    partials.into_inner().unwrap(),
                    expected.iter().cloned().map(clean).collect::<Vec<_>>()
                )
            }
        }
    }
}

#[test]
fn duplicate_targets_keep_attribution_and_order() {
    let episode = json!({"seasonNumber":1,"episodeNumber":2});
    let a = json!({"id":"1","provider":"a","access":{"url":"https://p.test","headers":{"A":"1","B":"2"}},"player":{"kind":"embed"},"availability":"unknown","episode":episode});
    let mut b = json!({"id":"2","provider":"b","access":{"headers":{"B":"2","A":"1"},"url":"https://p.test"},"player":{"kind":"embed"},"availability":"available","episode":episode});
    let mut first = b.clone();
    first["episode"]["episodeNumber"] = json!(1);
    let one = json!({"options":[a],"sourceProviders":[{"provider":"a"}]});
    let two = json!({"options":[b,first],"episodes":[{"seasonNumber":1,"episodeNumber":2,"title":"Two","options":[b]}],"sourceProviders":[{"provider":"a"},{"provider":"b"}]});
    let merged = merge::merge(&Value::Null, [&one, &two].into_iter());
    assert_eq!(merged["options"].as_array().unwrap().len(), 2);
    assert_eq!(merged["sourceProviders"].as_array().unwrap().len(), 2);
    b["attributions"] = json!([{"optionId":"1","provider":"a","availability":"unknown"},{"optionId":"2","provider":"b","availability":"available"}]);
    assert_eq!(merged["options"][0], b);
    assert_eq!(merged["episodes"][0]["options"], json!([b]));
    assert_eq!(merged["seasons"][0]["episodes"][1]["title"], "Two");
}

#[tokio::test]
async fn registered_order_and_key_policy() {
    let mut config = StreamingConfig {
        kodik: " kd ".into(),
        filmix: "fm".into(),
        collaps: "cl".into(),
        alloha: "al".into(),
        mirage: "mr".into(),
        veoveo: "vv".into(),
        ..Default::default()
    };
    let mut metadata = MetadataClient::new(|_| std::future::ready(Err(Error::Cancelled)));
    let series = || {
        serde_json::from_value::<StreamQuery>(
            json!({"type":"series","title":"Orbit","ids":{"kinopoisk":"43"}}),
        )
        .unwrap()
    };
    assert_eq!(config.key("kodik-streaming"), Some("kd"));
    assert_eq!(
        series()
            .prepare(&config, &mut metadata)
            .await
            .unwrap()
            .providers,
        [
            "kodik-streaming",
            "filmix-streaming",
            "collaps-streaming",
            "aderom-streaming",
            "veoveo-streaming",
            "videohub-streaming"
        ]
    );
    config.allow_public_embed_tokens = true;
    assert_eq!(
        series()
            .prepare(&config, &mut metadata)
            .await
            .unwrap()
            .providers,
        STREAM_PROVIDERS
            .into_iter()
            .filter(|&p| p != "aniliberty-streaming")
            .collect::<Vec<_>>()
    );
    let mut q = series();
    q.season_number = Some(1);
    q.episode_number = Some(1);
    assert_eq!(
        q.prepare(&config, &mut metadata).await.unwrap().providers,
        [
            "kodik-streaming",
            "filmix-streaming",
            "collaps-streaming",
            "alloha-streaming",
            "mirage-streaming",
            "veoveo-streaming",
            "videohub-streaming"
        ]
    );
    config.filmix_base = Some("HtTp://example.test".into());
    let p = Playback {
        config: &config,
        fetch: |_| std::future::ready(Err(Error::Cancelled)),
        clock: || 0,
        user_agent: "",
        anime_titles: None,
    };
    assert_eq!(
        p.availability(series(), &mut metadata).await,
        Err(Error::InvalidQuery)
    );
}

#[test]
fn unsafe_outputs_and_ambiguous_episodes() {
    for url in [
        "https://user@cdn.test",
        "http://localhost.",
        "http://[::ffff:127.0.0.1]",
        "http://10.0.0.1",
        "https://cdn.test/\n",
    ] {
        assert_eq!(output_url(url), None)
    }
    let q = json!({"type":"anime","ids":{"shikimori":"21"},"seasonNumber":2,"episodeNumber":1,"absoluteEpisodeNumber":3,"animeReleaseEpisode":{"releaseIndex":1,"releaseEpisodeNumber":1,"releaseEpisodeCounts":[2,3]}});
    assert_eq!(verify_anime(&q, &[(1, 1), (1, 2), (1, 3)]), Some((1, 1)));
    assert_eq!(verify_anime(&q, &[(1, 1), (1, 3), (2, 1)]), None);
    assert_eq!(
        verify_anime(&q, &[(1, 1), (1, 2), (2, 1), (2, 3)]),
        Some((2, 1))
    );
}
