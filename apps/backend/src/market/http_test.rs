use axum::Router;
use reqwest::{Method, StatusCode as HttpStatus};
use serde_json::Value;
use sqlx::PgPool;
use tokio::net::TcpListener;

pub(super) async fn serve(app: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    origin
}

pub(super) async fn session(pool: &PgPool, owner: &str) -> String {
    let token = hex::encode(rand::random::<[u8; 32]>());
    sqlx::query(
        "INSERT INTO public.web_sessions(token_hash,actor_id,expires_at)
        VALUES(sha256(decode($1,'hex')),$2,clock_timestamp()+interval '1 hour')",
    )
    .bind(&token)
    .bind(owner)
    .execute(pool)
    .await
    .unwrap();
    format!("csh_session={token}")
}

pub(super) async fn api(
    url: &str,
    cookie: &str,
    write: Option<(&str, &Value)>,
) -> (HttpStatus, Value) {
    let mut req = reqwest::Client::new()
        .request(
            if write.is_some() {
                Method::POST
            } else {
                Method::GET
            },
            url,
        )
        .header("Cookie", cookie);
    if let Some((key, body)) = write {
        req = req
            .header("Idempotency-Key", key)
            .header("Content-Type", "application/json")
            .body(body.to_string());
    }
    let res = req.send().await.unwrap();
    let status = res.status();
    (
        status,
        serde_json::from_slice(&res.bytes().await.unwrap()).unwrap(),
    )
}
