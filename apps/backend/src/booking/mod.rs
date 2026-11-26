pub(crate) mod attempts;
mod funding;
pub(crate) mod index;
mod registry;
mod snapshot;
mod specialist;
mod terms;
mod view;
mod work;

pub(crate) use snapshot::check_deployment;
use snapshot::Snapshot;
pub(crate) use work::{check_storage, signing::run as run_delivery_signer};

use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use concordium_std::{schema::SchemaType, to_bytes, Amount};
use serde_json::{json, Value};
use sqlx::PgPool;

use crate::{
    chain,
    identity::{self, Actor, Mode},
    market,
};

#[derive(Debug)]
struct Error(StatusCode, String);
impl IntoResponse for Error {
    fn into_response(self) -> Response {
        (self.0, Json(json!({"error":self.1}))).into_response()
    }
}
type ApiResult<T> = Result<T, Error>;
enum AccessError {
    Session(identity::SessionError),
    Market(market::MarketError),
    Booking(Error),
}
impl From<Error> for AccessError {
    fn from(error: Error) -> Self {
        Self::Booking(error)
    }
}
impl IntoResponse for AccessError {
    fn into_response(self) -> Response {
        match self {
            Self::Session(e) => e.into_response(),
            Self::Market(e) => e.into_response(),
            Self::Booking(e) => e.into_response(),
        }
    }
}
type Reply = Result<Json<Value>, AccessError>;
fn bad(msg: &str) -> Error {
    Error(StatusCode::UNPROCESSABLE_ENTITY, msg.to_owned())
}
fn unavailable(e: impl std::fmt::Display) -> Error {
    tracing::warn!(error=%e,"booking dependency unavailable");
    Error(
        StatusCode::SERVICE_UNAVAILABLE,
        "Could not read the configured booking service. Try again.".into(),
    )
}
fn schema<T: SchemaType>() -> String {
    STANDARD.encode(to_bytes(&T::get_type()))
}
#[derive(Clone)]
struct Workspace {
    pool: PgPool,
    mode: Mode,
}
pub fn router(pool: PgPool, mode: Mode) -> Router {
    Router::new()
        .route("/api/proposals/:id/booking", get(view::read))
        .route("/api/proposals/:id/booking/finalized", get(view::finalized))
        .route("/api/proposals/:id/booking/prepare", post(funding::prepare))
        .merge(specialist::routes())
        .merge(registry::routes())
        .merge(work::routes())
        .merge(attempts::routes())
        .with_state(Workspace { pool, mode })
}

impl Workspace {
    async fn agreed(&self, h: &HeaderMap, id: &str) -> Result<(Actor, Value), AccessError> {
        let actor = identity::require_actor(&self.pool, h, self.mode)
            .await
            .map_err(AccessError::Session)?;
        let proposal = market::agreed(&self.pool, id, &actor)
            .await
            .map_err(AccessError::Market)?;
        Ok((actor, proposal))
    }
}
fn amount(v: Amount) -> String {
    v.micro_ccd().to_string()
}
#[cfg(test)]
#[allow(dead_code)]
#[path = "../../../../contracts/marketplace/tests/common/mod.rs"]
mod wasm_fixture;

#[cfg(test)]
mod tests;
