use super::{error, missing, offers, Market, Reply};
use crate::identity::{wallet_actor, Mode};
use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use concordium_rust_sdk::common::types::AccountAddress;
use serde_json::json;

pub(super) async fn view(State(market): State<Market>, Path(raw): Path<String>) -> Reply {
    let account: AccountAddress = raw.parse().map_err(|_| {
        error(
            StatusCode::BAD_REQUEST,
            "Invalid Concordium account address.",
        )
    })?;
    if market.mode == Mode::Local {
        return Err(missing());
    }

    let owner = wallet_actor(account);
    let mut tx = market.pool.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await?;
    let avatar_url: Option<String> =
        sqlx::query_scalar("SELECT avatar_url FROM public.profile_avatar_urls WHERE actor_id=$1")
            .bind(&owner.id)
            .fetch_optional(&mut *tx)
            .await?;
    let offers = offers::published_by(&mut tx, &owner.id).await?;
    tx.commit().await?;
    Ok(Json(json!({
        "network": "testnet",
        "address": account.get_alias_unchecked(0).to_string(),
        "avatarUrl": avatar_url,
        "offers": offers
    })))
}

#[cfg(test)]
mod tests;
