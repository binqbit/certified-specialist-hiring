use super::{chain_failure, digest, now_ms, Address, Failure, Verifier, CHAIN_ERROR, EXPIRED};
use crate::{
    proof::{self, ExpectedQualification, WalletPresentation},
    sign_confirmation, ConfirmationContext,
};
use axum::{extract::State, http::StatusCode, Json};
use concordium_std::{to_bytes, Timestamp};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PresentationInput {
    challenge: String,
    presentation: WalletPresentation,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ConfirmationOutput {
    marketplace: Address,
    marketplace_module: String,
    genesis_hash: String,
    request_id: String,
    terms_digest: String,
    expires_at: u64,
    parameter: String,
    specialist_deposit: String,
}

pub(super) async fn present(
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
