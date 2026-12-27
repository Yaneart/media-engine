use media_engine::{ExternalIds, MediaType, Namespace, RelatedQuery, get_related_media};

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), media_engine::Error> {
    let query = RelatedQuery {
        ids: ExternalIds::from([(Namespace::Shikimori, "101".into())]),
        r#type: MediaType::Anime,
        language: "ru".into(),
        limit: 100,
    };
    let result = get_related_media(
        query,
        || 0,
        |url| async move {
            assert_eq!(url, "https://shikimori.one/api/animes/101/related");
            Ok(br#"[{"relation":"Sequel","anime":{"id":102,"name":"Orbit II"}}]"#.to_vec())
        },
    )
    .await?;
    println!("{}", serde_json::to_string_pretty(&result).unwrap());
    Ok(())
}
