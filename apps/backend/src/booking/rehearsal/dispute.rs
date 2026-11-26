use super::{dataset, deliver, store_material, work, DEPLOYMENT};
use crate::booking::wasm_fixture::{
    assert_rejected, audit::audit_view, Fixture, AUDITOR, BUYER, FALLBACK, ISSUER, OTHER_BUYER,
    SPECIALIST,
};
use auditor_interface::{
    AuditAnswer, AuditCase, AuditVerdict, BinaryDecision, CaseCommitment, CaseKey, CasePhase,
    ReviewKey, ReviewRecord, ReviewRound, SubmitReview, VerdictSource,
};
use concordium_std::{AccountAddress, Amount, Duration};
use ed25519_dalek::SigningKey;
use marketplace::{
    ChangeInvoice, ClaimBalance, ClaimKey, ContractError, DeliveryRef, Digest, DisputeGround,
    InvoiceRef, OpenWorkDispute, RequestCorrection, WorkOutcome, WorkPhase,
};
use serde_json::{json, Value};
use sha2::{Digest as _, Sha256};
use std::collections::HashSet;

// The first record is the header, so source rows 3 and 4 must both be reported.
const DELIVERY: &str = "row_number,issue_type\n3,empty_id\n";

const ZERO: Amount = Amount::zero();

fn sha(data: impl AsRef<[u8]>) -> Digest {
    Sha256::digest(data).into()
}

fn missing_rows(expected: &[(usize, &'static str)]) -> Vec<(usize, &'static str)> {
    let reported = DELIVERY
        .lines()
        .skip(1)
        .map(|row| {
            let (number, issue) = row.split_once(',').unwrap();
            (number.parse::<usize>().unwrap(), issue)
        })
        .collect::<HashSet<_>>();
    expected
        .iter()
        .copied()
        .filter(|row| !reported.contains(row))
        .collect()
}

fn decline_change(
    f: &mut Fixture,
    id: Digest,
    delivery: DeliveryRef,
    reason: Digest,
    document: Digest,
) -> Value {
    f.call(
        BUYER,
        "requestCorrection",
        ZERO,
        &RequestCorrection { delivery, reason },
    )
    .unwrap();
    let original = work(f, id);
    let request = f.request(id);
    assert_eq!(original.phase, WorkPhase::CorrectionRequested);
    assert_eq!(original.correction_reason, Some(reason));
    let invoice = ChangeInvoice {
        id,
        agreement: original.agreement,
        expected_sequence: original.invoice_sequence,
        document,
        remaining_minutes: original.minutes - original.completed_minutes,
        added_minutes: 30,
        surcharge: Amount::from_micro_ccd(250_000),
        first_day: original.first_day,
        last_day: original.last_day,
        deadline: original.deadline,
        overtime: vec![],
    };
    let proposed = f
        .call(SPECIALIST, "proposeChange", ZERO, &invoice)
        .unwrap()
        .parse_return_value()
        .unwrap();
    let reference = InvoiceRef {
        id,
        agreement: original.agreement,
        invoice: proposed,
    };
    // The buyer withholds approval. Even the invoice author cannot activate it for them.
    assert_rejected(
        f.call(SPECIALIST, "approveChange", invoice.surcharge, &reference)
            .unwrap_err(),
        ContractError::Unauthorized,
    );
    assert_eq!(work(f, id).pending_invoice, Some(proposed));
    assert_eq!(f.request(id), request);
    f.call(SPECIALIST, "withdrawChange", ZERO, &reference)
        .unwrap();
    assert_rejected(
        f.call(BUYER, "approveChange", invoice.surcharge, &reference)
            .unwrap_err(),
        ContractError::InvalidInvoice,
    );
    let current = work(f, id);
    assert_eq!(
        (
            current.price,
            current.minutes,
            current.agreement,
            current.deadline
        ),
        (
            original.price,
            original.minutes,
            original.agreement,
            original.deadline
        )
    );
    assert_eq!(f.request(id), request);
    assert_eq!(current.pending_invoice, None);
    assert_eq!(current.phase, WorkPhase::CorrectionRequested);
    json!({"invoice":hex::encode(proposed),"proposedExtraMicroCcd":invoice.surcharge.micro_ccd,
        "proposedExtraMinutes":invoice.added_minutes,"buyerApproved":false,
        "removedBy":"specialist.withdrawChange","retainedMinutes":current.minutes,
        "retainedMicroCcd":current.price.micro_ccd,"phaseAfterWithdrawal":"CorrectionRequested",
        "sameAllocationsAndReserves":true})
}

async fn review_round(
    f: &mut Fixture,
    key: CaseKey,
    id: Digest,
    proposal_id: &str,
    round: ReviewRound,
    reports: [(AccountAddress, AuditAnswer, &str); 2],
) -> Vec<Value> {
    let mut records = Vec::new();
    for (who, answer, text) in reports {
        assert_eq!(case(f, key).phase, CasePhase::Panel(round));
        let report = store_material(f, id, proposal_id, DEPLOYMENT, text.as_bytes()).await;
        let balance = f.account_balance(who);
        let tx = f.registry_call(
            who,
            "submitReview",
            &SubmitReview {
                key,
                round,
                answer,
                report,
            },
        );
        assert_eq!(f.account_balance(who) + tx.transaction_fee, balance);
        let record: Option<ReviewRecord> = audit_view(
            f,
            "viewReview",
            &ReviewKey {
                key,
                round,
                auditor: who,
            },
        );
        assert_eq!(record, Some(ReviewRecord { answer, report }));
        records.push(json!({"auditor":who.to_string(),"answer":format!("{answer:?}"),"report":text,
            "digest":hex::encode(report),"energy":tx.energy_used.energy,"networkFeeMicroCcd":tx.transaction_fee.micro_ccd}));
    }
    records
}

fn case(f: &Fixture, key: CaseKey) -> AuditCase {
    audit_view::<Option<AuditCase>>(f, "viewCase", &key).unwrap()
}

async fn rule(f: &mut Fixture, id: Digest, claim: &OpenWorkDispute, proposal_id: &str) -> Value {
    assert_rejected(
        f.call(ISSUER, "openWorkDispute", ZERO, claim).unwrap_err(),
        ContractError::Unauthorized,
    );
    let key: CaseKey = f
        .call(BUYER, "openWorkDispute", ZERO, claim)
        .unwrap()
        .parse_return_value()
        .unwrap();
    let opened = case(f, key);
    assert_eq!(opened.phase, CasePhase::Response);
    assert_eq!(
        (
            opened.subject,
            opened.evidence,
            opened.claimant,
            opened.respondent
        ),
        (claim.agreement, claim.evidence, BUYER, SPECIALIST)
    );
    assert_eq!(opened.panel.threshold, 2);
    assert_eq!(opened.panel.members.len(), 2);
    let response = b"I considered the first ID authoritative and delivered the missing-ID list. I dispute the claim.";
    let reply = CaseCommitment {
        key,
        digest: store_material(f, id, proposal_id, DEPLOYMENT, response).await,
    };
    f.registry_call(SPECIALIST, "respondCase", &reply);
    assert_eq!(case(f, key).response, Some(reply.digest));
    f.chain
        .tick_block_time(Duration::from_millis(opened.windows.response_ms))
        .unwrap();
    assert_eq!(case(f, key).phase, CasePhase::Panel(ReviewRound::First));
    let first_reports = review_round(
        f,
        key,
        id,
        proposal_id,
        ReviewRound::First,
        [
            (AUDITOR, AuditAnswer::Yes, "The report omits source row 4."),
            (
                OTHER_BUYER,
                AuditAnswer::No,
                "I initially read the requirement as applying only to blank IDs.",
            ),
        ],
    )
    .await;
    let split = case(f, key);
    assert_eq!((split.first.yes, split.first.no), (1, 1));
    assert_eq!(split.phase, CasePhase::Panel(ReviewRound::Repeat));
    assert_rejected(
        f.call(ISSUER, "applyVerdict", ZERO, &id).unwrap_err(),
        ContractError::InvalidResolution,
    );
    let repeat_reports = review_round(
        f,
        key,
        id,
        proposal_id,
        ReviewRound::Repeat,
        [
            (
                OTHER_BUYER,
                AuditAnswer::Yes,
                "On re-reading the agreed criteria, the duplicate at row 4 is explicitly in scope.",
            ),
            (
                AUDITOR,
                AuditAnswer::Yes,
                "Rechecked both source rows and the exact report. Row 4 is still absent.",
            ),
        ],
    )
    .await;
    let decided = case(f, key);
    assert_eq!(
        decided.phase,
        CasePhase::Decided(AuditVerdict {
            key,
            subject: claim.agreement,
            question: opened.question,
            decision: BinaryDecision::Yes,
            source: VerdictSource::Panel(ReviewRound::Repeat)
        })
    );
    assert_eq!((decided.repeat.yes, decided.repeat.no), (2, 0));
    assert_eq!(decided.fallback_report, None);
    json!({"caseId":hex::encode(key.id),"questionDigest":hex::encode(opened.question),
        "claimant":BUYER.to_string(),"respondent":SPECIALIST.to_string(),"responseDigest":hex::encode(reply.digest),
        "threshold":decided.panel.threshold,"first":{"yes":split.first.yes,"no":split.first.no,"reports":first_reports},
        "repeat":{"yes":decided.repeat.yes,"no":decided.repeat.no,"reports":repeat_reports},"decision":"claim upheld by repeat panel",
        "fallbackUsed":false})
}

fn collect(f: &mut Fixture, id: Digest, compensation: Amount) -> Value {
    let request = f.request(id);
    let reserved = request.reserves;
    let mut credits = Vec::new();
    let mut actual_fees = ZERO;
    for reviewer in request.panel.members {
        let fee = reviewer.fees.first_round + reviewer.fees.repeat_round;
        actual_fees += fee;
        credits.push((reviewer.account, fee));
    }
    credits.push((BUYER, reserved.work + reserved.buyer + compensation));
    credits.push((SPECIALIST, reserved.specialist - actual_fees - compensation));
    f.call(ISSUER, "applyVerdict", ZERO, &id).unwrap();
    let closed = work(f, id);
    assert_eq!(closed.phase, WorkPhase::Closed);
    assert_eq!(
        closed.outcome,
        Some(WorkOutcome::Verdict(BinaryDecision::Yes))
    );
    let reserves = f.request(id).reserves;
    assert_eq!(
        (reserves.work, reserves.buyer, reserves.specialist),
        (ZERO, ZERO, ZERO)
    );
    assert_rejected(
        f.call(BUYER, "applyVerdict", ZERO, &id).unwrap_err(),
        ContractError::WrongWorkPhase,
    );
    assert_eq!(
        f.view::<Amount>(
            "viewClaimable",
            &ClaimKey {
                id,
                account: FALLBACK
            }
        )
        .unwrap(),
        ZERO
    );
    let escrow = reserved.work + reserved.buyer + reserved.specialist;
    let before = f.balance();
    let mut withdrawals = Vec::new();
    let mut total = ZERO;
    for (account, amount) in credits {
        let key = ClaimKey { id, account };
        assert_eq!(f.view::<Amount>("viewClaimable", &key).unwrap(), amount);
        assert!(amount > ZERO);
        let balance = f.account_balance(account);
        let payload =
            crate::booking::wasm_fixture::payload(f.address, "marketplace.withdraw", ZERO, &id);
        let invoked = f
            .chain
            .contract_invoke(account, account.into(), 500_000.into(), payload.clone())
            .unwrap();
        let base_energy = concordium_rust_sdk::types::transactions::cost::base_cost(
            concordium_rust_sdk::types::transactions::construct::TRANSACTION_HEADER_SIZE
                + 1
                + payload.size() as u64,
            1,
        );
        let tx = f.call(account, "withdraw", ZERO, &id).unwrap();
        assert_eq!(tx.energy_used, invoked.energy_used + base_energy);
        let after = f.account_balance(account);
        assert_eq!(after + tx.transaction_fee, balance + amount);
        let ledger: ClaimBalance = f.view("viewClaimBalance", &key).unwrap();
        assert_eq!((ledger.credited, ledger.withdrawn), (amount, amount));
        assert_rejected(
            f.call(account, "withdraw", ZERO, &id).unwrap_err(),
            ContractError::NothingClaimable,
        );
        total += amount;
        withdrawals.push(json!({"account":account.to_string(), "creditedMicroCcd":amount.micro_ccd,
            "withdrawnMicroCcd":ledger.withdrawn.micro_ccd,"accountBeforeMicroCcd":balance.micro_ccd,
            "accountAfterMicroCcd":after.micro_ccd,"withdrawNetworkFeeMicroCcd":tx.transaction_fee.micro_ccd,
            "invokeEnergy":invoked.energy_used.energy,"withdrawEnergy":tx.energy_used.energy}));
    }
    assert_eq!(total, escrow);
    assert_eq!(f.balance(), before - escrow);
    json!({"workPriceMicroCcd":reserved.work.micro_ccd,"buyerDepositMicroCcd":reserved.buyer.micro_ccd,
        "specialistDepositMicroCcd":reserved.specialist.micro_ccd,
        "compensationMicroCcd":compensation.micro_ccd,"auditFeesMicroCcd":actual_fees.micro_ccd,
        "feePayer":"specialist","fallbackFeeMicroCcd":0,"totalWithdrawnMicroCcd":total.micro_ccd,
        "escrowBeforeWithdrawalsMicroCcd":before.micro_ccd,"escrowAfterWithdrawalsMicroCcd":f.balance().micro_ccd,
        "withdrawals":withdrawals})
}

pub(super) async fn run(
    f: &mut Fixture,
    id: Digest,
    criteria: &str,
    delivery_key: &SigningKey,
    proposal_id: &str,
) -> Value {
    let criterion = criteria.to_ascii_lowercase();
    assert!(
        criterion.contains("duplicat") && criterion.contains("row"),
        "Dispute demonstration requires agreed duplicate-ID row reporting: {criteria}"
    );
    let input = dataset::source();
    assert_eq!(input.lines().count(), 101);
    let expected = dataset::expected_ids(&input);
    let missing = missing_rows(&expected);
    assert_eq!(expected, [(3, "empty_id"), (4, "duplicate_id")]);
    assert_eq!(missing, [(4, "duplicate_id")]);
    let evidence = json!({"criterion":criteria,"sourceCsv":input,"deliveredCsv":DELIVERY,
        "expected":expected,"missingFromReport":missing});
    let evidence_bytes = serde_json::to_vec(&evidence).unwrap();

    let delivery = deliver(
        f,
        id,
        delivery_key,
        proposal_id,
        DEPLOYMENT,
        DELIVERY.as_bytes(),
    )
    .await;
    assert_eq!(delivery.content, sha(DELIVERY));
    let reason = store_material(
        f,
        id,
        proposal_id,
        DEPLOYMENT,
        b"Please include the duplicate identifier and its row, as agreed.",
    )
    .await;
    let document = store_material(
        f,
        id,
        proposal_id,
        DEPLOYMENT,
        b"Separate invoice: add a cross-file uniqueness check and 30 minutes.",
    )
    .await;
    let change = decline_change(f, id, delivery, reason, document);
    let claim = OpenWorkDispute {
        id,
        agreement: delivery.agreement,
        delivery: Some(delivery.content),
        ground: DisputeGround::Performance,
        clause: store_material(f, id, proposal_id, DEPLOYMENT, criteria.as_bytes()).await,
        evidence: store_material(f, id, proposal_id, DEPLOYMENT, &evidence_bytes).await,
        compensation: Amount::from_micro_ccd(100_000),
    };
    assert_eq!(claim.evidence, sha(&evidence_bytes));
    let audit = rule(f, id, &claim, proposal_id).await;
    let payouts = collect(f, id, claim.compensation);
    json!({"requestId":hex::encode(id),"agreementHash":hex::encode(delivery.agreement),
        "declinedChange":change,"clauseDigest":hex::encode(claim.clause),
        "deliveryDigest":hex::encode(delivery.content),"evidence":evidence,
        "evidenceDigest":hex::encode(claim.evidence),"audit":audit,"payouts":payouts,"outcome":"Closed"})
}
