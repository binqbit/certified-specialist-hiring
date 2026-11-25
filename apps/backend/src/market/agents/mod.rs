//! Owner-requested research and separately authorized negotiation.
mod brief_draft;
mod candidate_analysis;
mod context;
mod input;
mod negotiation;
mod proposal_research;
mod worker;
pub(crate) use worker::run;
pub(crate) mod provider;

use super::Market;
use axum::{routing::get, Router};

pub(super) fn routes() -> Router<Market> {
    Router::new()
        .route(
            "/api/agent/brief-draft",
            get(brief_draft::view).post(brief_draft::request),
        )
        .route(
            "/api/briefs/:id/matches/analysis",
            get(candidate_analysis::get).post(candidate_analysis::request),
        )
        .route(
            "/api/proposals/:id/agent/research",
            get(proposal_research::get).post(proposal_research::request),
        )
        .route(
            "/api/proposals/:id/agent/assessment",
            get(context::assessment::view),
        )
        .route("/api/proposals/:id/agent/context", get(context::context))
        .merge(negotiation::routes())
}
