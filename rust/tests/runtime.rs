use media_engine::*;
use serde_json::{Value, from_value, json};
use std::{
    future::{pending, ready},
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering::SeqCst},
    },
    time::Duration,
};
use tokio::time::{Instant, advance, sleep, timeout};

fn unavailable(name: &str) -> Error {
    Error::Providers(vec![Failure {
        provider: name.into(),
        retryable: true,
        message: "offline".into(),
        code: FailureCode::ProviderUnavailable,
    }])
}
fn related(id: usize) -> RelatedQuery {
    from_value(
        json!({"type":"anime","language":"ru","ids":{"shikimori":id.to_string()},"limit":100}),
    )
    .unwrap()
}
fn movie() -> DetailsQuery {
    from_value(json!({"type":"movie","language":"ru","ids":{"tmdb":"10"}})).unwrap()
}
fn query() -> StreamQuery {
    from_value(json!({"type":"movie","title":"Orbit","year":2025,"ids":{"kinopoisk":"43"}}))
        .unwrap()
}
fn config() -> EngineConfig {
    EngineConfig {
        tmdb_configured: true,
        streaming: StreamingConfig {
            collaps: "fixture".into(),
            ..Default::default()
        },
        ..Default::default()
    }
}
fn offline<T, U>(_: T) -> std::future::Ready<Result<U, Error>> {
    panic!("unexpected request")
}
fn reference(mode: &str) -> Value {
    let o = Command::new("node")
        .current_dir("..")
        .args([
            "--permission",
            "--allow-fs-read=.",
            "scripts/rust-runtime.mjs",
            mode,
        ])
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    serde_json::from_slice(&o.stdout).unwrap()
}

#[tokio::test(start_paused = true)]
#[ignore = "requires Node 26 and built SDK"]
async fn typescript_cache_retry_circuit() {
    let ts = reference("--trace");
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let engine = Engine::new(
        config(),
        move |r| {
            let n = count.fetch_add(1, SeqCst) + 1;
            async move {
                tokio::task::yield_now().await;
                match n {
                    1 | 10 => {
                        Ok(br#"[{"relation":"Sequel","anime":{"id":102,"name":"Next"}}]"#.to_vec())
                    }
                    4 => Err(Error::Providers(vec![Failure {
                        provider: r.source.into(),
                        code: FailureCode::ProviderUnauthorized,
                        retryable: false,
                        message: "401".into(),
                    }])),
                    5 => pending().await,
                    _ => Err(unavailable(r.source)),
                }
            }
        },
        offline,
    );
    let row = |v: Result<MetadataResponse<Vec<Relation>>, Error>| {
        let n = calls.load(SeqCst);
        match v {
            Ok(v) => json!([
                n,
                v.cached,
                v.stale,
                v.providers.failed.first().map(|e| &e.code),
                v.data.len()
            ]),
            Err(Error::Providers(f)) => json!([n, f[0].code]),
            _ => panic!(),
        }
    };
    let read = || engine.related(related(101));
    let (a, b) = tokio::join!(read(), read());
    let mut trace = vec![row(a), row(b)];
    for ms in [0, 300000, 0, 1800000, 0, 0, 0, 9999, 1, 0] {
        advance(Duration::from_millis(ms)).await;
        let start = Instant::now();
        trace.push(row(read().await));
        if ms == 1800000 {
            assert_eq!(start.elapsed(), Duration::from_secs(5))
        }
    }
    assert_eq!(json!(trace), ts["trace"]);
    for fresh in [false, true] {
        let mut cfg = config();
        cfg.fresh_details = fresh;
        let attempts = Arc::new(AtomicUsize::new(0));
        let count = attempts.clone();
        let body = ts["movie"].to_string();
        let sdk = Engine::new(
            cfg,
            move |r| {
                ready(if count.fetch_add(1, SeqCst) == 0 {
                    Err(unavailable(r.source))
                } else {
                    Ok(body.as_bytes().to_vec())
                })
            },
            offline,
        );
        let details = sdk.details(movie()).await.unwrap();
        assert_eq!(
            json!([
                attempts.load(SeqCst),
                details.data.unwrap().item.title,
                details
                    .providers
                    .failed
                    .iter()
                    .map(|e| &e.code)
                    .collect::<Vec<_>>()
            ]),
            ts["retry"]
        );
        assert_eq!(sdk.details(movie()).await.unwrap().cached, !fresh);
        advance(Duration::from_secs(15)).await;
        let (a, b) = tokio::join!(sdk.details(movie()), sdk.details(movie()));
        assert_eq!(a.unwrap().stale, !fresh);
        assert_eq!(b.unwrap().stale, !fresh);
        tokio::task::yield_now().await;
        assert_eq!(attempts.load(SeqCst), 3);
        assert!(!sdk.details(movie()).await.unwrap().stale);
        advance(Duration::from_secs(300)).await;
        assert_eq!(sdk.details(movie()).await.unwrap().stale, !fresh);
    }
}

#[tokio::test]
#[ignore = "requires Node 26 and built SDK, run alone for RSS"]
async fn playback_metrics() {
    let ts = reference("--metrics");
    let mut first = vec![];
    let mut complete = vec![];
    let count = Arc::new(AtomicUsize::new(0));
    for i in 0..11 {
        let data = ts.clone();
        let calls = count.clone();
        let engine = Engine::new(config(), offline, move |r| {
            calls.fetch_add(1, SeqCst);
            let (k, ms) = if r.provider == "collaps-streaming" {
                ("embed", 10)
            } else if r.url.path().contains("/video/") {
                ("video", 0)
            } else {
                ("playlist", 30)
            };
            let v = data[k].clone();
            async move {
                if ms > 0 {
                    sleep(Duration::from_millis(ms)).await
                }
                Ok(v)
            }
        });
        let start = Instant::now();
        let mut seen = false;
        engine
            .progressively(
                from_value(ts["query"].clone()).unwrap(),
                "",
                None,
                |frame| {
                    let elapsed = start.elapsed().as_secs_f64() * 1000.;
                    if !seen && !frame["availability"]["options"][0].is_null() {
                        assert_eq!(
                            frame["availability"]["options"][0]["provider"],
                            "collaps-streaming"
                        );
                        seen = true;
                        if i > 0 {
                            first.push(elapsed)
                        }
                    }
                    if frame["state"] == "complete" {
                        assert_eq!(
                            frame["availability"]["options"].as_array().unwrap().len(),
                            2
                        );
                        if i > 0 {
                            complete.push(elapsed)
                        }
                    }
                },
            )
            .await
            .unwrap();
    }
    assert_eq!(count.load(SeqCst), 33);
    let median = |mut v: Vec<f64>| {
        assert_eq!(v.len(), 10);
        v.sort_by(f64::total_cmp);
        (v[4] + v[5]) / 2.
    };
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    println!(
        "TS {} Rust first {:.2} ms complete {:.2} ms {}",
        ts["metrics"],
        median(first),
        median(complete),
        status.lines().find(|s| s.starts_with("VmHWM:")).unwrap()
    );
}

struct Active(Arc<AtomicUsize>);
impl Drop for Active {
    fn drop(&mut self) {
        self.0.fetch_sub(1, SeqCst);
    }
}
fn delayed(cfg: EngineConfig, active: Arc<AtomicUsize>, calls: Arc<AtomicUsize>) -> Engine {
    let start = Instant::now();
    Engine::with_clock(
        cfg,
        offline,
        move |r| {
            let active = active.clone();
            let calls = calls.clone();
            async move {
                calls.fetch_add(1, SeqCst);
                active.fetch_add(1, SeqCst);
                let _guard = Active(active);
                if r.provider == "collaps-streaming" {
                    sleep(Duration::from_millis(10)).await;
                    Ok(
                        json!({"results":[{"id":42,"kinopoisk_id":"43","type":"film","name":"Orbit","iframe_url":"//player.test/watch"}]}),
                    )
                } else if r.url.path().contains("/video/") {
                    Ok(json!({"sources":{"mpegHighUrl":"https://cdn.test/1.mp4"}}))
                } else {
                    sleep(Duration::from_millis(30)).await;
                    Ok(json!({"isSerial":false,"items":[{"vkId":1}]}))
                }
            }
        },
        move || 1700000000000 + start.elapsed().as_millis() as i64,
    )
}

#[tokio::test(start_paused = true)]
async fn cancel_before_and_between_snapshots() {
    for ms in [5, 15] {
        let active = Arc::new(AtomicUsize::new(0));
        let calls = Arc::new(AtomicUsize::new(0));
        let engine = delayed(config(), active.clone(), calls.clone());
        let mut frames = vec![];
        let mut other = vec![];
        let (aborted, neighbor) = tokio::join!(
            async {
                let result = timeout(
                    Duration::from_millis(ms),
                    engine.progressively(query(), "", None, |v| frames.push(v)),
                )
                .await;
                assert_eq!(active.load(SeqCst), if ms == 5 { 2 } else { 1 });
                result
            },
            engine.progressively(query(), "", None, |v| other.push(v))
        );
        assert!(aborted.is_err());
        neighbor.unwrap();
        assert_eq!(frames.len(), usize::from(ms == 15));
        assert!(frames.iter().all(|v| v["state"] == "pending"));
        assert_eq!(other.last().unwrap()["state"], "complete");
        assert_eq!(active.load(SeqCst), 0);
        assert_eq!(calls.load(SeqCst), 5);
    }
}
#[tokio::test(start_paused = true)]
async fn ordinary_waiters_expiry_and_agent() {
    let active = Arc::new(AtomicUsize::new(0));
    let calls = Arc::new(AtomicUsize::new(0));
    let engine = delayed(EngineConfig::default(), active.clone(), calls.clone());
    let read = || engine.availability(query(), "A", None);
    assert!(timeout(Duration::from_millis(5), read()).await.is_err());
    assert_eq!(active.load(SeqCst), 0);
    let (early, later) = tokio::join!(timeout(Duration::from_millis(5), read()), read());
    assert!(early.is_err());
    assert_eq!(later.unwrap()["state"]["status"], "complete");
    assert_eq!(calls.load(SeqCst), 3);
    let mut frames = vec![];
    engine
        .progressively(query(), "A", None, |v| frames.push(v))
        .await
        .unwrap();
    assert_eq!(frames.len(), 1);
    assert_eq!(frames[0]["availability"]["meta"]["cached"], true);
    assert_eq!(
        engine.availability(query(), "B", None).await.unwrap()["meta"]["cached"],
        false
    );
    advance(Duration::from_secs(298)).await;
    assert_eq!(read().await.unwrap()["meta"]["cached"], true);
    advance(Duration::from_secs(1)).await;
    assert_eq!(read().await.unwrap()["meta"]["cached"], false);
    assert_eq!(calls.load(SeqCst), 6);
}

#[tokio::test(start_paused = true)]
async fn degraded_embed_reuses_only_validated_video_without_extending_expiry() {
    let calls = Arc::new(AtomicUsize::new(0));
    let engine = delayed(config(), Arc::default(), calls.clone());
    let read = || engine.availability(query(), "A", None);
    let a = read().await.unwrap();
    advance(Duration::from_secs(30)).await;
    let b = read().await.unwrap();
    assert_eq!(calls.load(SeqCst), 4);
    assert_eq!(b["state"]["status"], "degraded");
    assert_eq!(b["meta"]["cached"], false);
    assert!(a["options"][1]["expiresAt"].is_string());
    assert_eq!(a["options"][1]["expiresAt"], b["options"][1]["expiresAt"]);
}
#[tokio::test(start_paused = true)]
async fn bounded_queue_cancel_and_reuse() {
    let active = Arc::new(AtomicUsize::new(0));
    let count = active.clone();
    let engine = Engine::new(
        config(),
        move |r| {
            let count = count.clone();
            async move {
                assert!(count.fetch_add(1, SeqCst) < 2);
                let _guard = Active(count);
                if r.url.contains("/999/") {
                    return Ok(b"[]".to_vec());
                }
                pending().await
            }
        },
        offline,
    );
    let mut tasks = vec![];
    for i in 1..=102 {
        let e = engine.clone();
        tasks.push(tokio::spawn(async move { e.related(related(i)).await }));
        tokio::task::yield_now().await;
    }
    tokio::task::yield_now().await;
    assert_eq!(active.load(SeqCst), 2);
    let Err(Error::Providers(f)) = engine.related(related(103)).await else {
        panic!()
    };
    assert_eq!(f[0].code, FailureCode::ProviderUnavailable);
    for t in &tasks {
        t.abort()
    }
    for t in tasks {
        assert!(t.await.unwrap_err().is_cancelled())
    }
    assert_eq!(active.load(SeqCst), 0);
    assert!(engine.related(related(999)).await.is_ok());
}

#[tokio::test(start_paused = true)]
async fn cancelled_half_open_probe_releases_exclusive_slot() {
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let engine = Engine::new(
        config(),
        move |r| {
            let n = count.fetch_add(1, SeqCst);
            async move {
                match n {
                    0..6 => Err(unavailable(r.source)),
                    6 => pending().await,
                    _ => Ok(b"[]".to_vec()),
                }
            }
        },
        offline,
    );
    for i in 1..=3 {
        assert!(engine.related(related(i)).await.is_err())
    }
    advance(Duration::from_secs(10)).await;
    let (aborted, blocked) = tokio::join!(
        timeout(Duration::from_millis(10), engine.related(related(4))),
        async {
            sleep(Duration::from_millis(2)).await;
            engine.related(related(5)).await
        }
    );
    assert!(aborted.is_err());
    assert!(blocked.is_err());
    assert_eq!(calls.load(SeqCst), 7);
    engine.related(related(6)).await.unwrap();
    assert_eq!(calls.load(SeqCst), 8);
}
#[tokio::test(start_paused = true)]
async fn primary_retry_and_fallback_share_deadlines() {
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let engine = Engine::new(
        config(),
        move |r| {
            let n = count.fetch_add(1, SeqCst);
            async move {
                if n == 0 {
                    sleep(Duration::from_millis(1500)).await;
                    return Err(unavailable(r.source));
                }
                pending().await
            }
        },
        offline,
    );
    let start = Instant::now();
    let Err(Error::Providers(f)) = engine.details(movie()).await else {
        panic!()
    };
    assert_eq!(f.len(), 3);
    assert!(
        f[1..]
            .iter()
            .all(|e| e.code == FailureCode::ProviderTimeout)
    );
    assert_eq!(start.elapsed(), Duration::from_secs(5));
    assert_eq!(calls.load(SeqCst), 3);
}

#[tokio::test(start_paused = true)]
async fn identity_negative_cache_and_parallel_timeouts() {
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let engine = Engine::new(
        config(),
        move |r| {
            count.fetch_add(1, SeqCst);
            async move {
                if r.source == "wikidata-identity" {
                    Ok(b"{}".to_vec())
                } else {
                    pending().await
                }
            }
        },
        offline,
    );
    let input = json!({"imdb":"tt1234567"});
    for _ in 0..2 {
        engine
            .resolve_identity(MediaType::Movie, &input)
            .await
            .unwrap();
    }
    assert_eq!(calls.load(SeqCst), 1);
    advance(Duration::from_secs(300)).await;
    engine
        .resolve_identity(MediaType::Movie, &input)
        .await
        .unwrap();
    assert_eq!(calls.load(SeqCst), 2);
    let start = Instant::now();
    let v = engine
        .resolve_identity(MediaType::Anime, &json!({"shikimori":"101"}))
        .await
        .unwrap();
    assert_eq!(start.elapsed(), Duration::from_secs(5));
    assert_eq!(v.diagnostics.len(), 2);
    assert!(
        v.diagnostics
            .iter()
            .all(|e| matches!(e, Diagnostic::SourceTimeout { .. }))
    );
}

#[tokio::test(start_paused = true)]
async fn search_retry_and_empty_ttl() {
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let engine = Engine::new(
        config(),
        move |r| {
            let n = count.fetch_add(1, SeqCst);
            ready(match r.source {
                "tmdb-official" if n == 0 => Err(unavailable(r.source)),
                "tmdb-official" => Ok(br#"{"results":[]}"#.to_vec()),
                "wikidata" => Ok(br#"{"search":[]}"#.to_vec()),
                _ => Ok(br#"{"metas":[]}"#.to_vec()),
            })
        },
        offline,
    );
    let read = || {
        engine.search(SearchQuery {
            title: Some("Orbit".into()),
            r#type: Some(MediaType::Movie),
            ..Default::default()
        })
    };
    let a = read().await.unwrap();
    assert!(a.providers.failed.is_empty(), "{:?}", a.providers);
    assert!(a.data.is_empty());
    let n = calls.load(SeqCst);
    assert!(n >= 4);
    advance(Duration::from_secs(14)).await;
    assert!(read().await.unwrap().cached);
    assert_eq!(calls.load(SeqCst), n);
    advance(Duration::from_secs(1)).await;
    let b = read().await.unwrap();
    assert!(!b.cached && !b.stale);
    assert_eq!(calls.load(SeqCst), 2 * n - 1);
}
#[tokio::test(start_paused = true)]
async fn lru_and_mutation_isolation() {
    let engine = Engine::new(config(), |_| ready(Ok(b"[]".to_vec())), offline);
    for i in 1..=500 {
        engine.related(related(i)).await.unwrap();
    }
    let mut copy = engine.related(related(1)).await.unwrap();
    assert!(copy.cached);
    copy.providers.successful.clear();
    engine.related(related(501)).await.unwrap();
    assert_eq!(
        engine
            .related(related(1))
            .await
            .unwrap()
            .providers
            .successful,
        ["shikimori"]
    );
    assert!(!engine.related(related(2)).await.unwrap().cached);
}

#[tokio::test(start_paused = true)]
async fn slow_neighbor_cannot_outlive_reused_source() {
    let start = Instant::now();
    let clock = move || 1700000000000 + start.elapsed().as_millis() as i64;
    let calls = Arc::new(AtomicUsize::new(0));
    let n = calls.clone();
    let engine = Engine::with_clock(
        config(),
        offline,
        move |r| {
            let n = n.clone();
            async move {
                if r.provider == "collaps-streaming" {
                    sleep(Duration::from_secs(4)).await;
                    return Err(unavailable(r.provider));
                }
                if r.url.path().contains("/video/") {
                    n.fetch_add(1, SeqCst);
                    return Ok(json!({"sources":{"mpegHighUrl":"https://cdn.test/1.mp4"}}));
                }
                Ok(json!({"isSerial":false,"items":[{"vkId":1}]}))
            }
        },
        clock,
    );
    let a = engine.availability(query(), "A", None).await.unwrap();
    advance(Duration::from_secs(294)).await;
    let b = engine.availability(query(), "A", None).await.unwrap();
    assert_ne!(a["options"][0]["expiresAt"], b["options"][0]["expiresAt"]);
    assert_eq!(calls.load(SeqCst), 2);
}

#[tokio::test(start_paused = true)]
async fn cancelled_transport_stops_parallel_metadata() {
    let engine = Engine::new(
        config(),
        |r| async move {
            if r.source == "anilist" {
                return Err(Error::Cancelled);
            }
            pending().await
        },
        offline,
    );
    let mut q = related(101);
    q.ids.insert(Namespace::AniList, "201".into());
    let start = Instant::now();
    assert_eq!(engine.related(q).await.unwrap_err(), Error::Cancelled);
    assert!(start.elapsed().is_zero());
}

#[tokio::test(start_paused = true)]
async fn streaming_timeouts_release_both_providers() {
    let active = Arc::new(AtomicUsize::new(0));
    let count = active.clone();
    let engine = Engine::new(config(), offline, move |_| {
        let count = count.clone();
        async move {
            count.fetch_add(1, SeqCst);
            let _guard = Active(count);
            pending().await
        }
    });
    let start = Instant::now();
    let (result, ()) = tokio::join!(engine.availability(query(), "", None), async {
        sleep(Duration::from_secs(11)).await;
        assert_eq!(active.load(SeqCst), 1);
    });
    let Err(Error::Providers(errors)) = result else {
        panic!()
    };
    assert_eq!(errors.len(), 2);
    assert!(
        errors
            .iter()
            .all(|e| e.code == FailureCode::ProviderTimeout)
    );
    assert_eq!(start.elapsed(), Duration::from_secs(20));
    assert_eq!(active.load(SeqCst), 0);
}

#[tokio::test(start_paused = true)]
async fn stale_route_is_selected_after_identity_resolution() {
    let requests = Arc::new(AtomicUsize::new(0));
    let n = requests.clone();
    let sdk = Engine::new(
        config(),
        move |r| {
            let n = n.clone();
            async move {
                let v = match r.source {
                    "wikidata-identity" if r.url.contains("wbgetentities") => {
                        json!({"entities":{"Q1":{"id":"Q1","claims":{
                        "P31":[{"mainsnak":{"datavalue":{"value":{"id":"Q11424"}}}}],
                        "P2603":[{"mainsnak":{"datavalue":{"value":"43"}}}],
                        "P4947":[{"mainsnak":{"datavalue":{"value":"10"}}}]
                        }}}})
                    }
                    "wikidata-identity" => {
                        json!({"query":{"searchinfo":{"totalhits":1},"search":[{"title":"Q1"}]}})
                    }
                    "tmdb-official" if n.fetch_add(1, SeqCst) == 0 => {
                        json!({"id":10,"title":"Orbit","overview":"Описание","release_date":"2025-01-01","poster_path":"/p.jpg","backdrop_path":"/b.jpg"})
                    }
                    _ => pending().await,
                };
                Ok(v.to_string().into_bytes())
            }
        },
        offline,
    );
    let input =
        || from_value(json!({"type":"movie","language":"ru","ids":{"kinopoisk":"43"}})).unwrap();
    let a = sdk.details(input()).await.unwrap();
    assert!(a.data.is_some());
    assert_eq!(a.identities.len(), 1);
    advance(Duration::from_secs(300)).await;
    let b = timeout(Duration::from_millis(1), sdk.details(input()))
        .await
        .unwrap()
        .unwrap();
    assert!(b.stale);
    assert_eq!(b.identities.len(), 1);
}

#[tokio::test(start_paused = true)]
async fn cache_claims_by_verified_anchor() {
    for verified in [true, false] {
        let requests = Arc::new(AtomicUsize::new(0));
        let n = requests.clone();
        let engine = Engine::new(
            config(),
            move |r| {
                let v = if r.source == "shikimori-identity" {
                    n.fetch_add(1, SeqCst);
                    if verified {
                        json!({"id":101})
                    } else {
                        json!({"id":102,"myanimelist_id":103})
                    }
                } else {
                    json!([])
                };
                ready(Ok(v.to_string().into_bytes()))
            },
            offline,
        );
        let ids = json!({"shikimori":"101"});
        for delay in [0, 300, 3300] {
            advance(Duration::from_secs(delay)).await;
            let r = engine
                .resolve_identity(MediaType::Anime, &ids)
                .await
                .unwrap();
            assert_eq!(r.ids.len(), 1);
        }
        assert_eq!(requests.load(SeqCst), if verified { 2 } else { 3 });
    }
}
