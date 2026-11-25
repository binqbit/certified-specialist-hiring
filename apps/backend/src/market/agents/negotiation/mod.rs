//! Version-bound owner authority, participant dialogue, intents and durable model turns.
pub(super) mod dialogue;
mod intents;
pub(super) mod jobs;
pub(super) mod model;
pub(super) mod settings;

use crate::market::Market;
use axum::{
    routing::{get, post, put},
    Router,
};

pub(super) fn routes() -> Router<Market> {
    Router::new()
        .route(
            "/api/proposals/:id/agent/reviews/:review/resolve",
            post(dialogue::resolve),
        )
        .route(
            "/api/proposals/:id/agent/clarifications",
            post(dialogue::question),
        )
        .route(
            "/api/proposals/:id/agent/clarifications/:question/answer",
            post(dialogue::reply),
        )
        .route("/api/proposals/:id/agent/model", post(model::authorize))
        .route(
            "/api/proposals/:id/agent/jobs",
            get(jobs::history).post(jobs::enqueue),
        )
        .route("/api/proposals/:id/agent/policy", put(settings::set_policy))
        .route(
            "/api/proposals/:id/agent/mandate",
            put(settings::set_mandate),
        )
        .route(
            "/api/proposals/:id/agent/intents",
            get(settings::history).post(intents::submit),
        )
}
