use media_engine::*;
use serde_json::{Value, json};
use std::{
    cell::Cell,
    future::pending,
    sync::Arc,
    task::{Context, Waker},
};

fn query() -> RelatedQuery {
    serde_json::from_value(json!({
        "ids":{"shikimori":"101"}, "language":"ru", "type":"anime", "limit":100
    }))
    .unwrap()
}

#[tokio::test]
async fn replays_ts_request_and_complete_response() {
    let baseline: Value =
        serde_json::from_str(include_str!("../../docs/rust-baseline.json")).unwrap();
    let case = baseline["operations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|op| op["operation"] == "getRelatedMedia")
        .unwrap();
    let input = serde_json::from_value(case["input"].clone()).unwrap();
    let mut calls = Vec::new();
    let result = get_related_media(
        input,
        || 0,
        |url| {
            let route = url.strip_prefix("https://").unwrap();
            calls.push(json!({"method":"GET", "route":route, "params":""}));
            std::future::ready(Ok(
                serde_json::to_vec(&baseline["responses"][route]).unwrap()
            ))
        },
    )
    .await
    .unwrap();
    assert_eq!(json!(calls), case["calls"]);
    assert_eq!(json!(result), case["result"]);
    assert!(result.relations[0].item.status.is_none());
}

async fn run(data: Value) -> RelatedResponse {
    let now = Cell::new(41);
    get_related_media(
        query(),
        || now.get(),
        |_| async {
            now.set(58);
            Ok(serde_json::to_vec(&data).unwrap())
        },
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn empty_is_success_and_time_is_measured() {
    let response = run(json!([])).await;
    assert_eq!(response.meta.took_ms, 17);
    assert!(response.relations.is_empty());
    assert_eq!(response.meta.providers.successful, ["shikimori"]);
    assert!(response.meta.providers.failed.is_empty());
}

#[tokio::test]
async fn missing_fields_are_omitted_and_manga_is_skipped() {
    let response = run(json!([{"manga":{"id":3}},{"anime":{"id":2,"name":"Moon"}}])).await;
    assert_eq!(
        json!(response.relations[0].item),
        json!({
            "id":"shikimori:anime:2","ids":{"shikimori":"2"},"type":"anime",
            "title":"Moon","originalTitle":"Moon"
        })
    );
}

#[tokio::test]
async fn conflicting_ids_stay_separate_and_duplicate_keeps_first_count() {
    let response = run(json!([
        {"relation":"Sequel","anime":{"id":2,"name":"Moon","status":"released","episodes":12}},
        {"relation":"Sequel","anime":{"id":3,"name":"Moon","episodes_aired":6}},
        {"relation":"Sequel","anime":{"id":2,"name":"Moon","episodes":24}},
        {"relation":"Prequel","anime":{"id":2,"name":"Moon"}}
    ]))
    .await;
    let rows = response.relations;
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].item.status, Some("ended"));
    assert_eq!(rows[0].item.episodes_count, Some(12));
    assert_eq!(rows[0].sources.len(), 1);
    assert_eq!(rows[1].item.ids[&Namespace::Shikimori], "3");
    assert_eq!(rows[1].item.episodes_count, Some(6));
    assert_eq!(rows[2].kind, "prequel");
}

#[tokio::test]
async fn invalid_id_never_reaches_transport() {
    let mut input = query();
    input.ids.insert(Namespace::Shikimori, "1/other".into());
    let error = get_related_media(input, || 0, |_| async { panic!() })
        .await
        .unwrap_err();
    assert_eq!(error, Error::InvalidQuery);
}

#[tokio::test]
async fn invalid_payload_is_a_provider_failure() {
    let error = get_related_media(query(), || 0, |_| async { Ok(b"{}".to_vec()) })
        .await
        .unwrap_err();
    let Error::Providers(failed) = error else {
        panic!()
    };
    assert_eq!(failed[0].provider, "shikimori");
    assert_eq!(failed[0].code, FailureCode::ProviderInvalidResponse);
    assert!(!failed[0].retryable);
}

#[tokio::test]
async fn transport_cancellation_remains_distinct() {
    let error = get_related_media(query(), || 0, |_| async { Err(Error::Cancelled) })
        .await
        .unwrap_err();
    assert_eq!(error, Error::Cancelled);
}

#[test]
fn dropping_lookup_releases_pending_transport() {
    let resource = Arc::new(());
    let mut lookup = Box::pin(get_related_media(
        query(),
        || 0,
        |_| {
            let lease = resource.clone();
            async move {
                let _lease = lease;
                pending().await
            }
        },
    ));
    assert!(
        lookup
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
            .is_pending()
    );
    assert_eq!(Arc::strong_count(&resource), 2);
    drop(lookup);
    assert_eq!(Arc::strong_count(&resource), 1);
}

#[tokio::test]
async fn malformed_id_does_not_hide_a_valid_neighbor() {
    let response = run(json!([
        {"anime":{"id":"3"}},
        {"anime":{"id":2,"name":"Moon","episodes":-1,"episodes_aired":4}}
    ]))
    .await;
    assert_eq!(response.relations.len(), 1);
    assert_eq!(response.relations[0].item.episodes_count, Some(4));
}

#[tokio::test]
async fn ignores_malformed_entries_beyond_the_limit() {
    let mut input = query();
    input.limit = 1;
    let response = get_related_media(
        input,
        || 0,
        |_| async { Ok(br#"[{"anime":{"id":2}},{"anime":{"id":3,"name":[]}}]"#.to_vec()) },
    )
    .await
    .unwrap();
    assert_eq!(response.relations.len(), 1);
}
