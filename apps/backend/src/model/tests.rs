use super::*;
use axum::{
    http::{HeaderMap, StatusCode},
    routing::post,
    Json, Router,
};
use tokio::net::TcpListener;

fn completed(text: &str) -> Value {
    json!({"status":"completed","output":[{"type":"reasoning"},{"type":"message","role":"assistant",
        "status":"completed","content":[{"type":"output_text","text":text}]}]})
}

#[test]
fn accepts_only_a_completed_structured_decision() {
    let valid = completed(r#"{"choice":1}"#);
    assert_eq!(parse_decision(&valid), Ok(json!({"choice":1})));
    for (path, value) in [
        ("/status", json!("incomplete")),
        ("/output/1/content/0/type", json!("refusal")),
        ("/output/1/status", json!("in_progress")),
        ("/output/1/content/0/text", json!("null")),
        ("/output/1/content/0/text", json!("not JSON")),
        ("/output/1/type", json!("function_call")),
        ("/output/1/role", json!("user")),
    ] {
        let mut invalid = valid.clone();
        *invalid.pointer_mut(path).unwrap() = value;
        assert_eq!(parse_decision(&invalid), Err(Error::InvalidOutput));
    }
    let mut twice = valid;
    let duplicate = twice["output"][1].clone();
    twice["output"].as_array_mut().unwrap().push(duplicate);
    assert_eq!(parse_decision(&twice), Err(Error::InvalidOutput));
}

#[tokio::test]
async fn responses_request_uses_selected_model_strict_schema_and_no_storage() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let router = Router::new()
        .route(
            "/v1/responses",
            post(|headers: HeaderMap, Json(body): Json<Value>| async move {
                assert_eq!(headers[AUTHORIZATION], "Bearer fixture-only");
                assert_eq!(body["model"], "selected-model");
                assert_eq!(body["store"], false);
                assert_eq!(body["instructions"], "Test instructions");
                assert_eq!(body["input"][0]["role"], "user");
                assert_eq!(body["text"]["format"]["type"], "json_schema");
                assert_eq!(body["text"]["format"]["strict"], true);
                Json(completed(r#"{"choice":1}"#))
            }),
        )
        .route("/busy", post(|| async { StatusCode::TOO_MANY_REQUESTS }))
        .route("/rejected", post(|| async { StatusCode::UNAUTHORIZED }));
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let mut client = Client::build(
        format!("{base}/v1/responses"),
        "selected-model".into(),
        "fixture-only",
    )
    .unwrap();
    for (path, expected) in [
        ("/v1/responses", Ok(json!({"choice":1}))),
        ("/busy", Err(Error::Unavailable)),
        ("/rejected", Err(Error::Rejected)),
    ] {
        client.endpoint = format!("{base}{path}");
        assert_eq!(
            client
                .decide(
                    "Test instructions",
                    &json!({"input":"synthetic"}),
                    "test",
                    &json!({"type":"object"})
                )
                .await,
            expected
        );
    }
    server.abort();
}

#[test]
fn redacts_identifying_references_without_joining_lines() {
    assert_eq!(prompt_text("Read https://example.invalid/file\n2xdTv8awN1BjgYEw8W1BVXVtiEwG2b29U8KoZQqJr9VH76ZLbo supplies CSV."),
               "Read [reference]\n[reference] supplies CSV.");
}
