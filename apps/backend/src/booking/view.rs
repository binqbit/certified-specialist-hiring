//! Display the current booking and the funding choices available at the finalized block.
use super::{
    amount, bad, index, schema, terms, unavailable, ApiResult, Reply, Snapshot, Workspace,
};
use crate::{identity::Actor, market};
use auditor_interface::{AuditorList, AuditorQuote, PanelQuote};
use axum::{
    extract::{Path, State},
    http::HeaderMap,
    Json,
};
use concordium_rust_sdk::{constants::TESTNET_GENESIS_BLOCK_HASH, contract_client::ViewError};
use marketplace::{ConfirmRequest, QualificationPolicy, Request};
use marketplace_chain::chain::Chain;
use serde_json::{json, Value};

fn reviewer(v: &AuditorQuote) -> Value {
    json!({"account":v.account.to_string(),"revision":v.revision.to_string(),"termsHash":hex::encode(v.terms_hash),
        "first":amount(v.fees.first_round),"repeat":amount(v.fees.repeat_round),"fallback":amount(v.fees.fallback)})
}
pub(super) fn panel(q: &PanelQuote) -> Value {
    json!({"members":q.members.iter().map(reviewer).collect::<Vec<_>>(),"threshold":q.threshold,"fallback":reviewer(&q.fallback),
        "first":amount(q.first_round_fee),"repeat":amount(q.repeat_round_fee),"budget":amount(q.arbitration_budget)})
}
pub(super) fn request_summary(r: &Request) -> Value {
    json!({"status":format!("{:?}",r.status),"termsDigest":hex::encode(r.terms_digest),"agreementHash":hex::encode(r.terms.agreement_hash),
        "policyHash":hex::encode(r.terms.policy_hash),"policyId":hex::encode(r.terms.qualification),"workPrice":amount(r.terms.work_price),"buyerDeposit":amount(r.terms.buyer_deposit),
        "specialistDeposit":amount(r.terms.specialist_deposit),"deadline":terms::timestamp(r.terms.deadline),"expiresAt":terms::timestamp(r.terms.expires_at),
        "firstDay":r.terms.first_day,"lastDay":r.terms.last_day,
        "allocations":r.allocations.iter().map(|a| json!({"day":a.day,"ordinaryMinutes":a.ordinary_minutes,"overtimeMinutes":a.overtime_minutes})).collect::<Vec<_>>(),
        "reserves":{"work":amount(r.reserves.work),"client":amount(r.reserves.buyer),"specialist":amount(r.reserves.specialist)},
        "panel":panel(&r.panel)})
}
fn pending_capacity(
    terms: &marketplace::Terms,
    now: u64,
    calendar: &[marketplace::BookingDay],
) -> Value {
    let mut missing = terms.minutes;
    let mut eligible = Vec::new();
    for (day, entry) in (terms.first_day..=terms.last_day).zip(calendar) {
        if let Some(capacity) = entry
            .capacity
            .filter(|v| v.ends_at.timestamp_millis() > now && v.starts_at < terms.deadline)
        {
            eligible.push(day);
            missing = missing.saturating_sub(capacity.free_minutes);
        }
    }
    json!({"shortfall":missing,"eligibleDays":eligible,"deadlineValid":calendar.last().is_some_and(|v|v.utc_deadline_valid)})
}

pub(super) async fn read(
    State(w): State<Workspace>,
    h: HeaderMap,
    Path(id): Path<String>,
) -> Reply {
    let (actor, p) = w.agreed(&h, &id).await?;
    if actor.id.starts_with("local:") {
        return Ok(Json(json!({"mode":"local"})));
    }
    let mut result = read_live(&w, &id, &p, &actor).await?;
    result["walletAttempts"] =
        super::attempts::history(&w.pool, &id, &super::attempts::deployment_key()?, &actor.id)
            .await?;
    Ok(Json(result))
}
async fn read_live(w: &Workspace, id: &str, p: &Value, actor: &Actor) -> ApiResult<Value> {
    let mut s = Snapshot::finalized().await.map_err(unavailable)?;
    let buyer = terms::account(p["clientId"].as_str().unwrap_or_default())?;
    let specialist = terms::account(p["specialistId"].as_str().unwrap_or_default())?;
    let salt: Option<Vec<u8>> = sqlx::query_scalar(
        "SELECT salt FROM public.booking_keys WHERE proposal_id=$1 AND deployment=$2",
    )
    .bind(id)
    .bind(&s.key)
    .fetch_optional(&w.pool)
    .await
    .map_err(unavailable)?;
    let mut result = json!({"mode":"testnet","block":s.head.block.to_string(),"genesisHash":hex::encode(TESTNET_GENESIS_BLOCK_HASH),"confirmSchema":schema::<ConfirmRequest>(),"digestSchema":schema::<[u8;32]>(),
        "marketplace":{"index":s.head.market.address.index.to_string(),"subindex":s.head.market.address.subindex.to_string()},"marketplaceModule":s.module.to_string(),"request":null});
    if let Some(salt) = salt {
        let salt = salt
            .try_into()
            .map_err(|_| unavailable("invalid stored salt"))?;
        let request_id = terms::request_id(buyer, salt);
        result["requestId"] = json!(hex::encode(request_id));
        if let Some(r) = Chain::request_at(&mut s.head.market, s.head.block, request_id)
            .await
            .map_err(unavailable)?
        {
            if r.terms.agreement_hash != terms::agreement_digest(p)?
                || r.buyer != buyer
                || r.terms.specialist != specialist
            {
                return Err(bad("The finalized booking does not match this agreement."));
            }
            result["request"] = request_summary(&r);
            result["review"]=sqlx::query_scalar::<_,Value>("SELECT review FROM public.booking_reviews WHERE proposal_id=$1 AND deployment=$2 AND terms_digest=$3")
                .bind(id).bind(&s.key).bind(r.terms_digest.as_slice()).fetch_optional(&w.pool).await.map_err(unavailable)?.unwrap_or(Value::Null);
            let can_confirm = r.status == marketplace::RequestStatus::Pending
                && p["specialistId"] == actor.id
                && s.head.time_ms < r.terms.expires_at.timestamp_millis();
            if (can_confirm || r.status == marketplace::RequestStatus::Confirmed)
                && !result["review"].is_null()
            {
                let has_work = s.has_work_record(request_id).await.map_err(unavailable)?;
                result["workAvailable"] = json!(has_work);
                if can_confirm && has_work {
                    let calendar = market::matching::calendar_at(
                        &s.head,
                        specialist,
                        r.terms.first_day,
                        r.terms.last_day,
                    )
                    .await
                    .map_err(unavailable)?;
                    result["capacity"] = pending_capacity(&r.terms, s.head.time_ms, &calendar);
                }
            }
            return Ok(result);
        }
    }
    if p["status"] == "legacyReview" || !s.head.supports_work {
        return Ok(result);
    }
    if std::env::var_os("CSH_VERIFIER_URL").is_none() {
        return Err(bad(
            "Configure the Web3 ID verifier before funding a new request.",
        ));
    }
    result["workFunding"] =
        json!({"deliveryKey":terms::delivery_key(&s.head.config)?.map(|k|hex::encode(k.0))});
    let qualification = terms::qualification(p)?;
    let policy = s
        .head
        .market
        .view::<_, Option<QualificationPolicy>, ViewError>(
            "viewQualification",
            &qualification,
            s.head.block,
        )
        .await
        .map_err(unavailable)?
        .ok_or_else(|| bad("The selected Web3 ID policy is absent from this marketplace."))?;
    let offer = s.enabled_offer(specialist).await?;
    let list = s
        .audit()
        .await
        .map_err(unavailable)?
        .view::<_, Option<AuditorList>, ViewError>("viewList", &offer.trusted_list, s.head.block)
        .await
        .map_err(unavailable)?
        .ok_or_else(|| bad("The specialist’s trusted auditor list is unavailable."))?;
    result["qualification"] = json!({"id":hex::encode(qualification),"code":policy.qualification_code,"registry":format!("<{},{}>",policy.registry.index,policy.registry.subindex),"issuerKey":hex::encode(policy.issuer_key.0)});
    result["list"] = json!({"name":list.name,"revision":offer.trusted_list.revision.to_string(),"members":list.members.iter()
        .filter(|a| **a!=buyer && **a!=specialist).map(ToString::to_string).collect::<Vec<_>>()});
    Ok(result)
}
pub(super) async fn finalized(
    State(w): State<Workspace>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Reply {
    w.agreed(&headers, &id).await?;
    let mut db = w.pool.acquire().await.map_err(unavailable)?;
    let value = index::for_proposal(&mut db, &id)
        .await
        .map_err(unavailable)?;
    Ok(Json(json!({"finalized":value})))
}
