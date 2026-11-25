mod specialist;
mod storage;
mod work;
pub(crate) use work::signing::run as run_delivery_signer;
pub(crate) mod sync;
mod terms;

use auditor_interface::{AuditorList, AuditorQuote, PanelQuote};
use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use concordium_rust_sdk::{
    base::hashes::BlockHash,
    constants::TESTNET_GENESIS_BLOCK_HASH,
    contract_client::{ContractClient, ViewError},
};
use concordium_std::{schema::SchemaType, to_bytes, Amount};
use marketplace::{ConfirmRequest, QualificationPolicy, Request, SetOffer, SubmitAuditableRequest};
use rand::{rngs::OsRng, RngCore};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::PgPool;
use marketplace_chain::chain::Chain;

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
        .route("/api/proposals/:id/booking", get(read))
        .route(
            "/api/proposals/:id/booking/finalized",
            get(sync::projection),
        )
        .route("/api/proposals/:id/booking/prepare", post(prepare))
        .merge(specialist::routes())
        .merge(work::routes())
        .with_state(Workspace { pool, mode })
}

struct Snapshot {
    market: ContractClient<()>,
    block: BlockHash,
    now: u64,
    config: marketplace::Config,
    key: String,
    module: concordium_std::ModuleReference,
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
    async fn snapshot(&self) -> ApiResult<Snapshot> {
        let (deployment, chain) = chain::configured().await.map_err(unavailable)?;
        let (market, block, now, config) = chain.finalized_market().await.map_err(unavailable)?;
        let key = deployment.key();
        Ok(Snapshot {
            market,
            block,
            now,
            config,
            key,
            module: deployment.module,
        })
    }
}
impl Snapshot {
    async fn supports_work(&mut self) -> ApiResult<bool> {
        let info = self
            .market
            .client
            .get_instance_info(self.market.address, self.block)
            .await
            .map_err(unavailable)?
            .response;
        Ok(info.entrypoints().iter().any(|entry| {
            entry.as_receive_name().get_chain_name() == "marketplace.submitWorkRequest"
        }))
    }
    async fn confirmed_work(&mut self, id: [u8; 32]) -> ApiResult<bool> {
        if !self.supports_work().await? {
            return Ok(false);
        }
        let record = self
            .market
            .view::<_, Option<marketplace::WorkRecord>, ViewError>("viewWork", &id, self.block)
            .await
            .map_err(unavailable)?;
        Ok(record.is_some())
    }
    async fn audit(&self) -> ApiResult<ContractClient<()>> {
        let mut client = self.market.client.clone();
        let info = client
            .get_instance_info(self.config.auditor_registry, self.block)
            .await
            .map_err(unavailable)?
            .response;
        if info.source_module() != self.config.auditor_registry_module
            || info.name().as_contract_name().contract_name() != "auditor_registry"
        {
            return Err(unavailable("unexpected audit module"));
        }
        Ok(ContractClient::new(
            client,
            self.config.auditor_registry,
            info.name().clone(),
        ))
    }
    async fn offer(&mut self, p: &Value) -> ApiResult<SetOffer> {
        let specialist = terms::account(p["specialistId"].as_str().unwrap_or_default())?;
        self.market.view::<_,Option<SetOffer>,ViewError>("viewOffer",&specialist,self.block).await.map_err(unavailable)?
            .filter(|o|o.enabled).ok_or_else(||bad("The specialist must enable their on-chain offer and trusted auditor list before booking."))
    }
}
fn amount(v: Amount) -> String {
    v.micro_ccd().to_string()
}
fn reviewer(v: &AuditorQuote) -> Value {
    json!({"account":v.account.to_string(),"revision":v.revision.to_string(),"termsHash":hex::encode(v.terms_hash),
        "first":amount(v.fees.first_round),"repeat":amount(v.fees.repeat_round),"fallback":amount(v.fees.fallback)})
}
fn panel(q: &PanelQuote) -> Value {
    json!({"members":q.members.iter().map(reviewer).collect::<Vec<_>>(),"threshold":q.threshold,"fallback":reviewer(&q.fallback),
        "first":amount(q.first_round_fee),"repeat":amount(q.repeat_round_fee),"budget":amount(q.arbitration_budget)})
}
fn request_summary(r: &Request) -> Value {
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

async fn read(State(w): State<Workspace>, h: HeaderMap, Path(id): Path<String>) -> Reply {
    let (actor, p) = w.agreed(&h, &id).await?;
    if actor.id.starts_with("local:") {
        return Ok(Json(json!({"mode":"local"})));
    }
    read_live(&w, &id, &p, &actor)
        .await
        .map(Json)
        .map_err(AccessError::Booking)
}
async fn read_live(w: &Workspace, id: &str, p: &Value, actor: &Actor) -> ApiResult<Value> {
    let mut s = w.snapshot().await?;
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
    let mut result = json!({"mode":"testnet","block":s.block.to_string(),"genesisHash":hex::encode(TESTNET_GENESIS_BLOCK_HASH),"confirmSchema":schema::<ConfirmRequest>(),"digestSchema":schema::<[u8;32]>(),
        "marketplace":{"index":s.market.address.index.to_string(),"subindex":s.market.address.subindex.to_string()},"marketplaceModule":s.module.to_string(),"request":null});
    if let Some(salt) = salt {
        let salt = salt
            .try_into()
            .map_err(|_| unavailable("invalid stored salt"))?;
        let request_id = terms::request_id(buyer, salt);
        result["requestId"] = json!(hex::encode(request_id));
        if let Some(r) = Chain::request_at(&mut s.market, s.block, request_id)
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
            if r.status == marketplace::RequestStatus::Pending && p["specialistId"] == actor.id {
                let calendar = market::matching::calendar_at(
                    s.market.clone(),
                    s.block,
                    s.now,
                    specialist,
                    r.terms.first_day,
                    r.terms.last_day,
                )
                .await
                .map_err(unavailable)?;
                result["capacity"] = pending_capacity(&r.terms, s.now, &calendar);
            }
            result["review"]=sqlx::query_scalar::<_,Value>("SELECT review FROM public.booking_reviews WHERE proposal_id=$1 AND deployment=$2 AND terms_digest=$3")
                .bind(id).bind(&s.key).bind(r.terms_digest.as_slice()).fetch_optional(&w.pool).await.map_err(unavailable)?.unwrap_or(Value::Null);
            if r.status == marketplace::RequestStatus::Confirmed && !result["review"].is_null() {
                result["workAvailable"] = json!(s.confirmed_work(request_id).await?);
            }
            return Ok(result);
        }
    }
    if p["status"] == "legacyReview" {
        return Ok(result);
    }
    if std::env::var_os("CSH_VERIFIER_URL").is_none() {
        return Err(bad(
            "Configure the Web3 ID verifier before funding a new request.",
        ));
    }
    if s.supports_work().await? {
        result["workFunding"] =
            json!({"deliveryKey":terms::delivery_key(&s.config)?.map(|k|hex::encode(k.0))});
    }
    let qualification = terms::qualification(p)?;
    let policy = s
        .market
        .view::<_, Option<QualificationPolicy>, ViewError>(
            "viewQualification",
            &qualification,
            s.block,
        )
        .await
        .map_err(unavailable)?
        .ok_or_else(|| bad("The selected Web3 ID policy is absent from this marketplace."))?;
    let offer = s.offer(p).await?;
    let list = s
        .audit()
        .await?
        .view::<_, Option<AuditorList>, ViewError>("viewList", &offer.trusted_list, s.block)
        .await
        .map_err(unavailable)?
        .ok_or_else(|| bad("The specialist’s trusted auditor list is unavailable."))?;
    result["qualification"] = json!({"id":hex::encode(qualification),"code":policy.qualification_code,"registry":format!("<{},{}>",policy.registry.index,policy.registry.subindex),"issuerKey":hex::encode(policy.issuer_key.0)});
    result["list"] = json!({"name":list.name,"revision":offer.trusted_list.revision.to_string(),"members":list.members.iter()
        .filter(|a| **a!=buyer && **a!=specialist).map(ToString::to_string).collect::<Vec<_>>()});
    Ok(result)
}
async fn prepare(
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
    let mut s = w.snapshot().await?;
    let work_policy = sel.work_policy(s.supports_work().await?, &s.config)?;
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
    let quote=s.audit().await?.view::<_,PanelQuote,ViewError>("quotePanel",&selected,s.block).await.map_err(|e|match e {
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

fn prepare_response(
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

fn prepare_work_response(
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

#[cfg(test)]
#[allow(dead_code)]
#[path = "../../../../contracts/marketplace/tests/common/mod.rs"]
mod wasm_fixture;

#[cfg(test)]
mod tests;
