//! Prepare the exact funding parameter and the corresponding review for the wallet.
use super::{
    amount, bad, schema, terms, unavailable, view::panel, AccessError, ApiResult, Error, Reply,
    Snapshot, Workspace,
};
use crate::market;
use auditor_interface::PanelQuote;
use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use concordium_rust_sdk::contract_client::ViewError;
use concordium_std::to_bytes;
use marketplace::SubmitAuditableRequest;
use rand::{rngs::OsRng, RngCore};
use serde_json::{json, Value};

pub(super) async fn prepare(
    State(w): State<Workspace>,
    h: HeaderMap,
    Path(id): Path<String>,
    Json(selection): Json<terms::Selection>,
) -> Reply {
    let (actor, p) = w.agreed(&h, &id).await?;
    if p["clientId"] != actor.id || actor.id.starts_with("local:") {
        return Err(AccessError::Booking(Error(
            StatusCode::FORBIDDEN,
            "Only the testnet client can prepare funding.".into(),
        )));
    }
    if p["status"] != "agreed" {
        return Err(AccessError::Booking(bad(
            "Both owners must approve the exact quote before preparing funding.",
        )));
    }
    prepare_live(&w, &id, &p, selection)
        .await
        .map(Json)
        .map_err(AccessError::Booking)
}
async fn prepare_live(
    w: &Workspace,
    id: &str,
    p: &Value,
    sel: terms::Selection,
) -> ApiResult<Value> {
    if std::env::var_os("CSH_VERIFIER_URL").is_none() {
        return Err(bad(
            "Configure the Web3 ID verifier before funding a new request.",
        ));
    }
    let buyer = terms::account(p["clientId"].as_str().unwrap_or_default())?;
    let specialist = terms::account(p["specialistId"].as_str().unwrap_or_default())?;
    let mut s = Snapshot::finalized().await.map_err(unavailable)?;
    let work_policy = sel.work_policy(s.supports_work().await.map_err(unavailable)?, &s.config)?;
    let offer = s.offer(p).await?;
    let selected = sel.panel(offer)?;
    if selected
        .members
        .iter()
        .chain([&selected.fallback])
        .any(|a| *a == buyer || *a == specialist)
    {
        return Err(bad("The two parties cannot review their own work."));
    }
    let quote=s.audit().await.map_err(unavailable)?.view::<_,PanelQuote,ViewError>("quotePanel",&selected,s.block).await.map_err(|e|match e {
        ViewError::QueryFailed(_)=>bad("The panel, majority threshold, active reviewers or fallback do not meet the trusted list rules."),
        _=>unavailable(e)})?;
    let pricing = terms::Pricing {
        offer,
        panel: selected,
        quote,
        config: s.config,
        now: s.now,
    };
    let mut salt = [0u8; 32];
    OsRng.try_fill_bytes(&mut salt).map_err(unavailable)?;
    let mut input = terms::build(p, &sel, &pricing, salt)?;
    if !market::matching::funding_feasible(s.market.clone(), s.block, s.now, &input.request.terms)
        .await
        .map_err(unavailable)?
    {
        return Err(bad("The accepted qualification or requested capacity is no longer available. Review the proposal before funding."));
    }
    let mut tx = w.pool.begin().await.map_err(unavailable)?;
    sqlx::query("INSERT INTO public.booking_keys(proposal_id,deployment,salt) VALUES($1,$2,$3) ON CONFLICT DO NOTHING")
        .bind(id).bind(&s.key).bind(salt.as_slice()).execute(&mut *tx).await.map_err(unavailable)?;
    let stored: Vec<u8> = sqlx::query_scalar(
        "SELECT salt FROM public.booking_keys WHERE proposal_id=$1 AND deployment=$2",
    )
    .bind(id)
    .bind(&s.key)
    .fetch_one(&mut *tx)
    .await
    .map_err(unavailable)?;
    input.request.salt = stored
        .try_into()
        .map_err(|_| unavailable("invalid stored salt"))?;
    input.request.id = terms::request_id(buyer, input.request.salt);
    let (terms_digest, prepared) = if let Some(policy) = work_policy {
        input
            .request
            .terms
            .deadline
            .checked_add(concordium_std::Duration::from_millis(policy.review_ms))
            .and_then(|end| input.windows.deadline_from(end))
            .ok_or_else(|| bad("The review and arbitration windows exceed the supported dates."))?;
        prepare_work_response(buyer, &pricing, &sel, input, policy)
    } else {
        prepare_response(buyer, &pricing, &sel, &input)
    };
    sqlx::query(
        "INSERT INTO public.booking_reviews(proposal_id,deployment,terms_digest,review)
         VALUES($1,$2,$3,$4) ON CONFLICT DO NOTHING",
    )
    .bind(id)
    .bind(&s.key)
    .bind(terms_digest.as_slice())
    .bind(&prepared["review"])
    .execute(&mut *tx)
    .await
    .map_err(unavailable)?;
    tx.commit().await.map_err(unavailable)?;
    Ok(prepared)
}

pub(super) fn prepare_response(
    buyer: concordium_std::AccountAddress,
    pricing: &terms::Pricing,
    selection: &terms::Selection,
    input: &SubmitAuditableRequest,
) -> ([u8; 32], Value) {
    let t = &input.request.terms;
    let digest = terms::hash(b"CSH:terms:v3", &(buyer, t));
    let review = json!({
        "requestId": hex::encode(input.request.id), "agreementHash": hex::encode(t.agreement_hash),
        "termsDigest": hex::encode(digest), "policy": selection.policy,
        "policyId": hex::encode(t.qualification), "policyHash": hex::encode(t.policy_hash),
        "windowsHours": selection.windows_hours, "buyer": buyer.to_string(),
        "specialist": t.specialist.to_string(), "minutes": t.minutes,
        "deadline": terms::timestamp(t.deadline), "expiresAt": terms::timestamp(t.expires_at),
        "workPrice": amount(t.work_price), "buyerDeposit": amount(t.buyer_deposit),
        "specialistDeposit": amount(t.specialist_deposit), "panel": panel(&pricing.quote),
        "amount": amount(t.work_price.checked_add(t.buyer_deposit).expect("funding amount checked when building the request"))
    });
    let audit = pricing.config.auditor_registry;
    let response = json!({
        "schema": schema::<SubmitAuditableRequest>(), "termsSchema": schema::<marketplace::Terms>(),
        "quoteSchema": schema::<PanelQuote>(), "audit": {
            "index": audit.index.to_string(), "subindex": audit.subindex.to_string(),
            "module": pricing.config.auditor_registry_module.to_string()
        },
        "parameter": hex::encode(to_bytes(input)), "review": review,
    });
    (digest, response)
}

pub(super) fn prepare_work_response(
    buyer: concordium_std::AccountAddress,
    pricing: &terms::Pricing,
    selection: &terms::Selection,
    mut funding: SubmitAuditableRequest,
    policy: marketplace::WorkPolicy,
) -> ([u8; 32], Value) {
    use sha2::{Digest, Sha256};
    funding.request.terms.policy_hash = Sha256::digest(marketplace::work_policy_message(
        &funding.policy_document,
        &funding.windows,
        &policy,
    ))
    .into();
    let (digest, mut prepared) = prepare_response(buyer, pricing, selection, &funding);
    prepared["method"] = json!("submitWorkRequest");
    prepared["review"]["delivery"] = json!({"deliveryKey":hex::encode(policy.delivery_key.0),"reviewHours":policy.review_ms/3_600_000,"maxCorrections":policy.max_corrections});
    let work = marketplace::SubmitWorkRequest {
        funding,
        work_policy: policy,
    };
    prepared["schema"] = json!(schema::<marketplace::SubmitWorkRequest>());
    prepared["parameter"] = json!(hex::encode(to_bytes(&work)));
    (digest, prepared)
}
