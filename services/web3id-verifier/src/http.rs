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
use concordium_std::{to_bytes, ContractAddress, Timestamp};
use ed25519_dalek::SigningKey;
use marketplace::Digest;
use rand::{rngs::OsRng, RngCore};
use serde::{Deserialize, Serialize};
use tokio::sync::Semaphore;

use crate::{
    chain::{Booking, Chain, EligibilityError},
    proof::{self, ExpectedQualification, WalletPresentation},
    sign_confirmation, ConfirmationContext,
};

#[axum::async_trait]
pub trait BookingReader: Send + Sync {
    async fn profile(
        &self,
        account: concordium_std::AccountAddress,
    ) -> anyhow::Result<crate::discovery::Portfolio>;
    async fn booking(&self, id: Digest) -> anyhow::Result<Booking>;
    async fn active_holder(&self, booking: &Booking, holder: Digest) -> anyhow::Result<()>;
}

#[axum::async_trait]
impl BookingReader for Chain {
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
        .route("/v1/challenges", post(challenge))
        .route("/v1/presentations", post(present))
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

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ChallengeInput {
    request_id: String,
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

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ChallengeOutput {
    request_id: String,
    challenge: String,
    network: Network,
    genesis_hash: String,
    marketplace: Address,
    marketplace_module: String,
    finalized_block: String,
    agreement_hash: String,
    policy_id: String,
    registry: Address,
    specialist: String,
    credential_type: String,
    qualification_code: String,
    terms_digest: String,
    specialist_deposit: String,
    expires_at: u64,
    buyer: String,
    work_price: String,
    minutes: u32,
    deadline: u64,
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

async fn challenge(
    State(app): State<Arc<Verifier>>,
    Json(input): Json<ChallengeInput>,
) -> Result<Json<ChallengeOutput>, Failure> {
    let id = digest(&input.request_id)?;
    let booking = app.pending_booking(id).await?;
    let terms = &booking.request.terms;
    let now = now_ms()?;
    let expires = now
        .min(booking.time_ms)
        .saturating_add(300_000)
        .min(terms.expires_at.timestamp_millis());
    if expires <= now.max(booking.time_ms) {
        return Err(EXPIRED);
    }
    let mut nonce = [0; 32];
    OsRng.try_fill_bytes(&mut nonce).map_err(|_| CHAIN_ERROR)?;
    let mut pending = app.challenges.lock().map_err(|_| CHAIN_ERROR)?;
    pending.retain(|_, p| p.expires > now);
    if pending.len() >= 4096 || pending.contains_key(&nonce) {
        return Err(BUSY);
    }
    pending.insert(
        nonce,
        Pending {
            id,
            terms: booking.request.terms_digest,
            qualification: terms.qualification,
            expires,
        },
    );
    Ok(Json(ChallengeOutput {
        request_id: hex::encode(id),
        challenge: hex::encode(nonce),
        network: app.network,
        genesis_hash: hex::encode(booking.config.network),
        marketplace: app.market.into(),
        marketplace_module: booking.marketplace_module.to_string(),
        finalized_block: booking.block.to_string(),
        agreement_hash: hex::encode(terms.agreement_hash),
        policy_id: hex::encode(terms.qualification),
        registry: booking.qualification.registry.into(),
        buyer: booking.request.buyer.to_string(),
        work_price: terms.work_price.micro_ccd().to_string(),
        minutes: terms.minutes,
        deadline: terms.deadline.timestamp_millis(),
        specialist: terms.specialist.to_string(),
        credential_type: booking.qualification.credential_type,
        qualification_code: booking.qualification.qualification_code,
        terms_digest: hex::encode(booking.request.terms_digest),
        specialist_deposit: terms.specialist_deposit.micro_ccd().to_string(),
        expires_at: expires,
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PresentationInput {
    challenge: String,
    presentation: WalletPresentation,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ConfirmationOutput {
    marketplace: Address,
    marketplace_module: String,
    genesis_hash: String,
    request_id: String,
    terms_digest: String,
    expires_at: u64,
    parameter: String,
    specialist_deposit: String,
}

async fn present(
    State(app): State<Arc<Verifier>>,
    axum::Extension(permit): axum::Extension<Arc<tokio::sync::OwnedSemaphorePermit>>,
    Json(input): Json<PresentationInput>,
) -> Result<Json<ConfirmationOutput>, Failure> {
    let nonce = digest(&input.challenge)?;
    let pending = app
        .challenges
        .lock()
        .map_err(|_| CHAIN_ERROR)?
        .remove(&nonce)
        .ok_or(EXPIRED)?;
    if now_ms()? >= pending.expires {
        return Err(EXPIRED);
    }
    let booking = app.pending_booking(pending.id).await?;
    if booking.request.terms_digest != pending.terms
        || booking.request.terms.qualification != pending.qualification
        || booking.time_ms >= pending.expires
    {
        return Err(EXPIRED);
    }
    let network = app.network;
    let (booking, holder) = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let expected = ExpectedQualification {
            challenge: nonce,
            network,
            registry: booking.qualification.registry,
            credential_type: &booking.qualification.credential_type,
            qualification_code: &booking.qualification.qualification_code,
            specialist: booking.request.terms.specialist,
        };
        let holder = proof::verify(
            &input.presentation,
            &expected,
            &booking.global,
            booking.issuer,
        )
        .map_err(|_| {
            (
                StatusCode::UNPROCESSABLE_ENTITY,
                "The presentation did not prove the required qualification and account.",
            )
        })?;
        Ok::<_, Failure>((booking, holder))
    })
    .await
    .map_err(|_| CHAIN_ERROR)??;
    app.chain
        .active_holder(&booking, holder)
        .await
        .map_err(chain_failure)?;
    if now_ms()? >= pending.expires {
        return Err(EXPIRED);
    }
    let context = ConfirmationContext {
        id: pending.id,
        terms_digest: pending.terms,
        qualification: pending.qualification,
        market: app.market,
        challenge: nonce,
        expires_at: Timestamp::from_timestamp_millis(pending.expires),
    };
    let input = sign_confirmation(&app.key, &booking.config, &context, holder);
    Ok(Json(ConfirmationOutput {
        marketplace: app.market.into(),
        marketplace_module: booking.marketplace_module.to_string(),
        genesis_hash: hex::encode(booking.config.network),
        request_id: hex::encode(input.id),
        terms_digest: hex::encode(input.terms_digest),
        expires_at: pending.expires,
        parameter: hex::encode(to_bytes(&input)),
        specialist_deposit: booking
            .request
            .terms
            .specialist_deposit
            .micro_ccd()
            .to_string(),
    }))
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
