mod briefs;
mod mutation;
mod offers;
mod proposals;

use axum::{
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use chrono::{NaiveDate, Utc};
use serde_json::{json, Value};
use sqlx::PgPool;

use crate::identity::{Actor, Mode};

#[derive(Clone)]
struct Market {
    pool: PgPool,
    mode: Mode,
}

pub fn router(pool: PgPool, mode: Mode) -> Router {
    Router::new()
        .route("/api/offers", get(offers::list).post(offers::create))
        .route("/api/offers/mine", get(offers::mine))
        .route("/api/offers/:id", get(offers::get).put(offers::edit))
        .route("/api/briefs", get(briefs::list).post(briefs::create))
        .route("/api/briefs/:id", get(briefs::get).put(briefs::edit))
        .route(
            "/api/proposals",
            get(proposals::list).post(proposals::invite),
        )
        .route("/api/proposals/:id", get(proposals::get))
        .route("/api/proposals/:id/quote", post(proposals::quote))
        .route("/api/proposals/:id/decision", post(proposals::decide))
        .with_state(Market { pool, mode })
}

pub use offers::seed_local;
pub(crate) use proposals::agreed;

type Result<T> = std::result::Result<T, MarketError>;
type Reply = Result<Json<Value>>;

pub(super) struct MarketError(Box<Response>);
impl IntoResponse for MarketError {
    fn into_response(self) -> Response {
        self.into()
    }
}

impl From<MarketError> for Response {
    fn from(error: MarketError) -> Self {
        *error.0
    }
}

impl From<sqlx::Error> for MarketError {
    fn from(err: sqlx::Error) -> Self {
        tracing::error!(error = %err, "marketplace database operation failed");
        error(
            StatusCode::SERVICE_UNAVAILABLE,
            "Workspace temporarily unavailable. Try again.",
        )
    }
}

fn error(code: StatusCode, message: &str) -> MarketError {
    MarketError(Box::new(
        (code, Json(json!({"error":message}))).into_response(),
    ))
}

fn invalid(message: &str) -> MarketError {
    error(StatusCode::UNPROCESSABLE_ENTITY, message)
}

fn missing() -> MarketError {
    error(StatusCode::NOT_FOUND, "Record not found.")
}

fn conflict() -> MarketError {
    error(
        StatusCode::CONFLICT,
        "This record has changed. Reload the latest version before continuing.",
    )
}

fn forbidden() -> MarketError {
    error(
        StatusCode::FORBIDDEN,
        "This action belongs to the other party.",
    )
}

async fn actor(market: &Market, headers: &HeaderMap) -> Result<Actor> {
    crate::identity::require_actor(&market.pool, headers, market.mode)
        .await
        .map_err(|err| MarketError(Box::new(err.into_response())))
}

fn field(value: &str, max: usize, name: &str) -> Result<()> {
    if value.trim().is_empty() || value.chars().count() > max || value.contains('\0') {
        return Err(invalid(&format!(
            "{name} is required and must fit within {max} characters."
        )));
    }
    Ok(())
}

fn amount(value: i64) -> Result<()> {
    if !(1..=9_007_199_254_740_991).contains(&value) {
        return Err(invalid(
            "Enter a positive amount in whole microCCD within the supported range.",
        ));
    }
    Ok(())
}

fn current_deadline(value: &str) -> Result<()> {
    let date = NaiveDate::parse_from_str(value, "%Y-%m-%d")
        .map_err(|_| invalid("Enter a valid UTC date in YYYY-MM-DD format."))?;
    if date.format("%Y-%m-%d").to_string() != value
        || value.len() != 10
        || date < Utc::now().date_naive()
    {
        return Err(invalid("The UTC deadline must be today or later."));
    }
    Ok(())
}

struct Payload<T>(T);
#[axum::async_trait]
impl<T, S> axum::extract::FromRequest<S> for Payload<T>
where
    T: serde::de::DeserializeOwned,
    S: Send + Sync,
{
    type Rejection = MarketError;
    async fn from_request(request: axum::extract::Request, state: &S) -> Result<Self> {
        let Json(value) = Json::<T>::from_request(request, state)
            .await
            .map_err(|err| error(err.status(), &err.body_text()))?;
        Ok(Self(value))
    }
}
