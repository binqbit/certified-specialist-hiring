use super::*;
use crate::booking::index;
use auditor_interface::{ReviewKey, ReviewRecord};
use concordium_rust_sdk::constants::TESTNET_GENESIS_BLOCK_HASH;

pub(super) async fn read(
    State(w): State<Workspace>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Reply {
    let actor = identity::require_actor(&w.pool, &headers, w.mode)
        .await
        .map_err(AccessError::Session)?;
    let Some(mut work) = resolve(&w, &actor, &id).await? else {
        return Ok(Json(
            json!({"supported":false,"mode": if w.mode==Mode::Local{"local"}else{"testnet"},
            "reason":"This booking has no confirmed work record in the configured marketplace."}),
        ));
    };
    let files = materials::list(&w.pool, &id, &work).await?;
    let case_view = case_view(&mut work).await?;
    let s = &mut work.snapshot;
    let r = &work.record;
    let invoice = if r.pending_invoice.is_some() {
        s.head
            .market
            .view::<_, Option<marketplace::ChangeInvoice>, ViewError>(
                "viewChange",
                &work.id,
                s.head.block,
            )
            .await
            .map_err(unavailable)?
            .map(|i| raw(&i))
            .transpose()?
    } else {
        None
    };
    let claim = s
        .head
        .market
        .view::<_, marketplace::ClaimBalance, ViewError>(
            "viewClaimBalance",
            &marketplace::ClaimKey {
                id: work.id,
                account: work.account,
            },
            s.head.block,
        )
        .await
        .map_err(unavailable)?;
    let claimable = claim
        .credited
        .checked_sub(claim.withdrawn)
        .ok_or_else(|| unavailable("invalid claim balance"))?;
    let outcome = r.outcome.map(super::outcome_name);
    let receipt = if let Some(delivery) = r.latest_delivery {
        read_receipt(&w.pool, &id, &s.key, work.id, r.agreement, delivery.content).await?
    } else {
        None
    };
    let mut result = json!({"supported":true,"mode":"testnet","role":work.role,"block":s.head.block.to_string(),
        "genesisHash":hex::encode(TESTNET_GENESIS_BLOCK_HASH),"requestId":hex::encode(work.id),
        "marketplace":{"index":s.head.market.address.index.to_string(),"subindex":s.head.market.address.subindex.to_string()},"marketplaceModule":s.module.to_string(),
        "audit":{"index":s.head.config.auditor_registry.index.to_string(),"subindex":s.head.config.auditor_registry.subindex.to_string(),"module":s.head.config.auditor_registry_module.to_string()},
        "buyer":work.request.buyer.to_string(),"specialist":work.request.terms.specialist.to_string(),"bookingStatus":format!("{:?}",work.request.status),
        "agreement":hex::encode(r.agreement),"phase":format!("{:?}",r.phase),"version":r.version,"minutes":r.minutes,
        "firstDay":r.first_day,"lastDay":r.last_day,"deadline":terms::timestamp(r.deadline),"price":amount(r.price),"completedMinutes":r.completed_minutes});
    result["walletAttempts"] =
        crate::booking::attempts::history(&w.pool, &id, &s.key, &actor.id).await?;
    let execution = json!({
        "invoiceSequence":r.invoice_sequence,"invoiceHash":r.pending_invoice.map(hex::encode),"invoice":invoice,
        "settlementSequence":r.settlement_sequence,"directSettlement":r.direct_settlement.as_ref().map(|v|Ok::<_,Error>(json!({
            "digest":hex::encode(v.digest),"proposer":v.proposer.to_string(),"terms":raw(&v.terms)?}))).transpose()?,
        "corrections":r.corrections,"maxCorrections":r.policy.max_corrections,"correctionReason":r.correction_reason.map(hex::encode),
        "reviewMs":r.policy.review_ms.to_string(),"outcome":outcome,"claimable":amount(claimable),"claimBalance":{"credited":amount(claim.credited),"withdrawn":amount(claim.withdrawn)},"case":case_view,
        "reserves":{"work":amount(work.request.reserves.work),"buyer":amount(work.request.reserves.buyer),"specialist":amount(work.request.reserves.specialist)},
        "latestDelivery":r.latest_delivery.map(|d|json!({"content":hex::encode(d.content),"submittedAt":terms::timestamp(d.submitted_at),"grantedAt":d.granted_at.map(terms::timestamp),"reviewEnds":d.review_ends.map(terms::timestamp)})),
        "accessReceipt":receipt,"schemas":schemas::parameters()});
    if let (Value::Object(fields), Value::Object(details)) = (&mut result, execution) {
        fields.extend(details);
    }
    result["materials"]=json!(files.iter().map(|f|json!({"digest":f.digest,"kind":f.kind,"bytes":f.bytes,"agreement":f.agreement,"uploader":f.uploader,"createdAt":f.created_at})).collect::<Vec<_>>());
    Ok(Json(result))
}

async fn read_receipt(
    pool: &PgPool,
    proposal: &str,
    deployment: &str,
    id: Digest,
    agreement: Digest,
    content: Digest,
) -> ApiResult<Option<Value>> {
    let row: Option<(i64, Vec<u8>)> = sqlx::query_as(
        "SELECT granted_at,signature FROM public.delivery_receipts
        WHERE proposal_id=$1 AND deployment=$2 AND agreement=$3 AND digest=$4",
    )
    .bind(proposal)
    .bind(deployment)
    .bind(hex::encode(agreement))
    .bind(hex::encode(content))
    .fetch_optional(pool)
    .await
    .map_err(unavailable)?;
    row.map(|(at, sig)| {
        raw(&marketplace::AccessReceipt {
            id,
            agreement,
            content,
            granted_at: concordium_std::Timestamp::from_timestamp_millis(at as u64),
            signature: concordium_std::SignatureEd25519(
                sig.try_into()
                    .map_err(|_| unavailable("invalid stored receipt"))?,
            ),
        })
    })
    .transpose()
}

async fn case_view(work: &mut Work) -> ApiResult<Value> {
    let mut case_view = Value::Null;
    if let (Some((case, replacement)), Some(d)) = (&work.case, work.record.dispute) {
        let phase = phase_label(case.phase);
        let active = replacement
            .active
            .map(|r| r.auditor.account)
            .unwrap_or(case.panel.fallback);
        case_view = json!({"id":hex::encode(d.key.id),"phase":phase,"deadline":terms::timestamp(case.deadline),
            "claimant":case.claimant.to_string(),"respondent":case.respondent.to_string(),"question":hex::encode(case.question),
            "ground":format!("{:?}",d.ground),"compensation":amount(d.compensation),"delivery":d.delivery.map(hex::encode),
            "clause":hex::encode(d.clause),"evidence":hex::encode(case.evidence),"response":case.response.map(hex::encode),
            "first":raw(&case.first)?,"repeat":raw(&case.repeat)?,"fallback":case.panel.fallback.to_string(),
            "activeFallback":active.to_string(),"replacementRevision":replacement.revision,
            "replacementProposal":replacement.proposal.map(|r|json!({"proposer":r.proposer.to_string(),
                "terms":{"auditor":{"account":r.terms.auditor.account.to_string(),"revision":r.terms.auditor.revision.to_string()},
                "fee":amount(r.terms.fee),"window_ms":r.terms.window_ms.to_string()}})),
            "settlementHash":match case.phase { CasePhase::Settled(digest) => Some(hex::encode(digest)), _ => case.settlement_offer.map(|s|hex::encode(s.digest)) },
            "settlementProposer":case.settlement_offer.map(|s|s.proposer.to_string()),
            "fallbackReport":case.fallback_report.map(hex::encode)});
        if let CasePhase::Decided(v) = case.phase {
            case_view["decision"] = json!(format!("{:?}", v.decision));
        }
        if work.role == "panel" {
            let mut audit = work.snapshot.audit().await.map_err(unavailable)?;
            for (round, name) in [
                (ReviewRound::First, "ownFirstReport"),
                (ReviewRound::Repeat, "ownRepeatReport"),
            ] {
                let review = audit
                    .view::<_, Option<ReviewRecord>, ViewError>(
                        "viewReview",
                        &ReviewKey {
                            key: d.key,
                            round,
                            auditor: work.account,
                        },
                        work.snapshot.head.block,
                    )
                    .await
                    .map_err(unavailable)?;
                case_view[name] = json!(review.map(|r| hex::encode(r.report)));
            }
        }
    }
    Ok(case_view)
}

pub(super) async fn assignments(State(w): State<Workspace>, headers: HeaderMap) -> Reply {
    let actor = identity::require_actor(&w.pool, &headers, w.mode)
        .await
        .map_err(AccessError::Session)?;
    if w.mode != Mode::Wallet {
        return Ok(Json(json!({"items":[]})));
    }
    let Some(d) = chain::deployment().map_err(unavailable)? else {
        return Ok(Json(json!({"items":[]})));
    };
    let key = d.key();
    let account = terms::account(&actor.id)?;
    let ids = index::reviewer_assignments(&w.pool, &key, &account)
        .await
        .map_err(unavailable)?;
    let mut rows = Vec::new();
    for id in ids {
        match resolve(&w, &actor, &id).await {
            Ok(Some(work)) if !work.party() => {
                rows.push(json!({"proposalId":id,"requestId":hex::encode(work.id)}))
            }
            Err(error) if error.0 != StatusCode::NOT_FOUND => return Err(error.into()),
            _ => (),
        }
    }
    Ok(Json(json!({"items":rows})))
}
