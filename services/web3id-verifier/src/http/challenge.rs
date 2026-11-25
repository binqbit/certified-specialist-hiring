use super::{digest, now_ms, Address, Failure, Pending, Verifier, BUSY, CHAIN_ERROR, EXPIRED};
use axum::{extract::State, Json};
use concordium_rust_sdk::web3id::did::Network;
use rand::{rngs::OsRng, RngCore};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct ChallengeInput {
    request_id: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ChallengeOutput {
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

pub(super) async fn issue(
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
