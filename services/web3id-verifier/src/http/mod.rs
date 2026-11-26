mod challenge;
mod presentation;

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

use axum::{
    extract::{DefaultBodyLimit, Request as HttpRequest, State},
    http::{header, StatusCode},
    middleware::{self, Next},
    response::Response,
    routing::{get, post},
    Json, Router,
};
use concordium_rust_sdk::web3id::did::Network;
use concordium_std::ContractAddress;
use ed25519_dalek::SigningKey;
use marketplace::Digest;
use serde::Serialize;
use tokio::sync::Semaphore;

use crate::chain::{Booking, Chain, EligibilityError};

#[axum::async_trait]
pub trait BookingReader: Send + Sync {
    async fn deployment(
        &self,
    ) -> anyhow::Result<(marketplace::Config, concordium_std::ModuleReference)>;
    async fn profile(
        &self,
        account: concordium_std::AccountAddress,
    ) -> anyhow::Result<crate::discovery::Portfolio>;
    async fn booking(&self, id: Digest) -> anyhow::Result<Booking>;
    async fn active_holder(&self, booking: &Booking, holder: Digest) -> anyhow::Result<()>;
}

#[axum::async_trait]
impl BookingReader for Chain {
    async fn deployment(
        &self,
    ) -> anyhow::Result<(marketplace::Config, concordium_std::ModuleReference)> {
        Ok((
            self.finalized_market().await?.config,
            self.module_reference(),
        ))
    }

    async fn profile(
        &self,
        account: concordium_std::AccountAddress,
    ) -> anyhow::Result<crate::discovery::Portfolio> {
        self.profile(account).await
    }
    async fn booking(&self, id: Digest) -> anyhow::Result<Booking> {
        self.booking(id).await
    }
    async fn active_holder(&self, booking: &Booking, holder: Digest) -> anyhow::Result<()> {
        self.active_holder(booking, holder).await
    }
}

struct Pending {
    id: Digest,
    terms: Digest,
    qualification: Digest,
    expires: u64,
}

struct Verifier {
    chain: Arc<dyn BookingReader>,
    market: ContractAddress,
    network: Network,
    key: SigningKey,
    challenges: Mutex<HashMap<Digest, Pending>>,
    workers: Arc<Semaphore>,
}

pub fn router(
    chain: Arc<dyn BookingReader>,
    market: ContractAddress,
    network: Network,
    key: SigningKey,
) -> Router {
    let app = Arc::new(Verifier {
        chain,
        market,
        network,
        key,
        challenges: Mutex::default(),
        workers: Arc::new(Semaphore::new(8)),
    });
    Router::new()
        .route("/v1/ready", get(readiness))
        .route(
            "/v1/recommendations",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "application/json")],
                    crate::discovery::RECOMMENDATIONS,
                )
            }),
        )
        .route(
            "/v1/specialists/:account/qualifications",
            get(specialist_profile),
        )
        .route("/v1/challenges", post(challenge::issue))
        .route("/v1/presentations", post(presentation::present))
        .layer(DefaultBodyLimit::max(128 * 1024))
        .layer(middleware::from_fn_with_state(app.clone(), bound_requests))
        .with_state(app)
}

type Failure = (StatusCode, &'static str);
const CHAIN_ERROR: Failure = (
    StatusCode::SERVICE_UNAVAILABLE,
    "Could not verify the pending booking and its issuer at the finalized block.",
);

fn chain_failure(error: anyhow::Error) -> Failure {
    match error.downcast_ref::<EligibilityError>() {
        Some(domain) => {
            let status = match domain {
                EligibilityError::BookingNotFound => StatusCode::NOT_FOUND,
                EligibilityError::BookingClosed | EligibilityError::CredentialInactive => {
                    StatusCode::CONFLICT
                }
            };
            (status, domain.message())
        }
        None => CHAIN_ERROR,
    }
}
const EXPIRED: Failure = (
    StatusCode::CONFLICT,
    "The challenge, booking or agreed terms are no longer current.",
);
const BUSY: Failure = (
    StatusCode::TOO_MANY_REQUESTS,
    "Verifier busy. Try again later.",
);

async fn readiness(State(app): State<Arc<Verifier>>) -> Result<Json<serde_json::Value>, Failure> {
    let (config, module) = app.chain.deployment().await.map_err(|_| CHAIN_ERROR)?;
    if config.verifier.0 != app.key.verifying_key().to_bytes() {
        return Err(CHAIN_ERROR);
    }
    Ok(Json(serde_json::json!({
        "marketplace": Address::from(app.market),
        "marketplaceModule": module.to_string(),
        "genesisHash": hex::encode(config.network),
    })))
}

async fn bound_requests(
    State(app): State<Arc<Verifier>>,
    mut req: HttpRequest,
    next: Next,
) -> Result<Response, Failure> {
    let permit = app.workers.clone().try_acquire_owned().map_err(|_| BUSY)?;
    // The proof task keeps a reference to this permit even if the HTTP client disconnects.
    let permit = Arc::new(permit);
    req.extensions_mut().insert(permit.clone());
    let mut response = next.run(req).await;
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
    Ok(response)
}

fn now_ms() -> Result<u64, Failure> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| d.as_millis().try_into().ok())
        .ok_or(CHAIN_ERROR)
}

fn digest(raw: &str) -> Result<Digest, Failure> {
    let mut bytes = [0; 32];
    hex::decode_to_slice(raw, &mut bytes).map_err(|_| {
        (
            StatusCode::BAD_REQUEST,
            "Expected a 32-byte hexadecimal identifier.",
        )
    })?;
    Ok(bytes)
}

#[derive(Serialize)]
struct Address {
    index: String,
    subindex: String,
}

impl From<ContractAddress> for Address {
    fn from(value: ContractAddress) -> Self {
        Self {
            index: value.index.to_string(),
            subindex: value.subindex.to_string(),
        }
    }
}

impl Verifier {
    async fn pending_booking(&self, id: Digest) -> Result<Booking, Failure> {
        let booking = self.chain.booking(id).await.map_err(chain_failure)?;
        if booking.config.verifier.0 != self.key.verifying_key().to_bytes() {
            return Err(CHAIN_ERROR);
        }
        Ok(booking)
    }
}

async fn specialist_profile(
    State(app): State<Arc<Verifier>>,
    axum::extract::Path(account): axum::extract::Path<String>,
) -> Result<Json<serde_json::Value>, Failure> {
    let account: concordium_std::AccountAddress = account
        .parse()
        .map_err(|_| (StatusCode::BAD_REQUEST, "Invalid Concordium account."))?;
    let account = account.get_alias_unchecked(0);
    let portfolio = app.chain.profile(account).await.map_err(|_| {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            "Could not read this profile at a finalized block.",
        )
    })?;
    Ok(Json(portfolio.evidence(account)))
}
