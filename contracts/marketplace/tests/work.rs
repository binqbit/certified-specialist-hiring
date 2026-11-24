#[allow(dead_code)]
mod common;
use auditor_interface::*;
use common::audit::{audit_view, WINDOWS};
use common::*;
use concordium_smart_contract_testing::{
    AccountAddress, Address, Amount, Duration, Energy, Signer,
};
use concordium_std::{PublicKeyEd25519, Serial, SignatureEd25519};
use ed25519_dalek::{Signer as _, SigningKey};
use marketplace::*;
use sha2::{Digest as _, Sha256};

const ZERO: Amount = Amount::zero();
fn key() -> SigningKey {
    SigningKey::from_bytes(&[0x71; 32])
}
fn policy() -> WorkPolicy {
    WorkPolicy {
        delivery_key: PublicKeyEd25519(key().verifying_key().to_bytes()),
        review_ms: 60_000,
        max_corrections: 1,
    }
}
fn fund(f: &mut Fixture, last: u32, minutes: u32) -> Digest {
    let wp = policy();
    let document = [44; 32];
    let terms = Terms {
        policy_hash: Sha256::digest(work_policy_message(&document, &WINDOWS, &wp)).into(),
        ..f.terms(last, minutes)
    };
    let request = f.request_params(BUYER, 1, terms);
    let id = request.id;
    f.call(
        BUYER,
        "submitWorkRequest",
        INITIAL_PAYMENT,
        &SubmitWorkRequest {
            funding: SubmitAuditableRequest {
                request,
                policy_document: document,
                windows: WINDOWS,
            },
            work_policy: wp,
        },
    )
    .unwrap();
    id
}
fn work(f: &Fixture, id: Digest) -> WorkRecord {
    f.view::<Option<WorkRecord>>("viewWork", &id)
        .unwrap()
        .unwrap()
}
fn balance(f: &Fixture, id: Digest, account: AccountAddress) -> Amount {
    f.view("viewClaimable", &ClaimKey { id, account }).unwrap()
}
fn booking() -> (Fixture, Digest) {
    let mut f = Fixture::new();
    f.set_day(FIRST_DAY, 60);
    let id = fund(&mut f, FIRST_DAY, 60);
    assert_eq!(work(&f, id).phase, WorkPhase::AwaitingConfirmation);
    f.confirm(&f.confirm_params(id, 1));
    (f, id)
}
fn submit(f: &mut Fixture, id: Digest, content: Digest) -> DeliveryRef {
    let w = work(f, id);
    f.call(
        SPECIALIST,
        "submitDelivery",
        ZERO,
        &SubmitDelivery {
            id,
            expected_agreement: w.agreement,
            previous_delivery: w.latest_delivery.map(|d| d.content),
            content,
        },
    )
    .unwrap();
    DeliveryRef {
        id,
        agreement: w.agreement,
        content,
    }
}
fn receipt(f: &Fixture, reference: DeliveryRef) -> AccessReceipt {
    let granted_at = f.chain.block_time();
    let signature = key().sign(&access_receipt_message(
        &f.config.network,
        f.address,
        &reference,
        BUYER,
        SPECIALIST,
        granted_at,
    ));
    AccessReceipt {
        id: reference.id,
        agreement: reference.agreement,
        content: reference.content,
        granted_at,
        signature: SignatureEd25519(signature.to_bytes()),
    }
}
fn deliver(f: &mut Fixture, id: Digest, content: Digest) -> DeliveryRef {
    let d = submit(f, id, content);
    f.call(ISSUER, "attestAccess", ZERO, &receipt(f, d))
        .unwrap();
    d
}
fn open(
    f: &mut Fixture,
    id: Digest,
    claimant: AccountAddress,
    ground: DisputeGround,
    comp: Amount,
) -> CaseKey {
    let w = work(f, id);
    f.call(
        claimant,
        "openWorkDispute",
        ZERO,
        &OpenWorkDispute {
            id,
            agreement: w.agreement,
            delivery: w.latest_delivery.map(|d| d.content),
            clause: [77; 32],
            evidence: [78; 32],
            ground,
            compensation: comp,
        },
    )
    .unwrap()
    .parse_return_value()
    .unwrap()
}
fn audit_updates(
    f: &mut Fixture,
    actor: AccountAddress,
    method: &str,
    input: &impl Serial,
) -> bool {
    f.chain
        .contract_update(
            Signer::with_one_key(),
            actor,
            Address::Account(actor),
            Energy::from(500_000),
            payload(
                f.config.auditor_registry,
                &format!("auditor_registry.{method}"),
                ZERO,
                input,
            ),
        )
        .is_ok()
}
fn report(f: &mut Fixture, key: CaseKey, answer: AuditAnswer) {
    f.chain
        .tick_block_time(Duration::from_millis(WINDOWS.response_ms))
        .unwrap();
    f.registry_call(
        AUDITOR,
        "submitReview",
        &SubmitReview {
            key,
            round: ReviewRound::First,
            answer,
            report: [82; 32],
        },
    );
}
fn later(f: &mut Fixture, millis: u64) {
    f.chain
        .tick_block_time(Duration::from_millis(millis))
        .unwrap();
}
fn c(micro: u64) -> Amount {
    Amount::from_micro_ccd(micro)
}

#[test]
fn two_signatures_same_version_correction_and_exact_once_owner_withdrawals() {
    let (mut f, id) = booking();
    let a = submit(&mut f, id, [1; 32]);
    let wrong = receipt(
        &f,
        DeliveryRef {
            content: [5; 32],
            ..a
        },
    );
    assert_rejected(
        f.call(
            ISSUER,
            "attestAccess",
            ZERO,
            &AccessReceipt {
                content: a.content,
                ..wrong
            },
        )
        .unwrap_err(),
        ContractError::InvalidAccessReceipt,
    );
    assert_rejected(
        f.call(BUYER, "acceptDelivery", ZERO, &a).unwrap_err(),
        ContractError::InvalidDelivery,
    );
    assert!(work(&f, id).latest_delivery.unwrap().review_ends.is_none());
    f.call(ISSUER, "attestAccess", ZERO, &receipt(&f, a))
        .unwrap();
    let until = work(&f, id).latest_delivery.unwrap().review_ends.unwrap();
    assert_rejected(
        f.call(ISSUER, "attestAccess", ZERO, &receipt(&f, a))
            .unwrap_err(),
        ContractError::WrongWorkPhase,
    );
    later(&mut f, 1_000);
    f.call(
        BUYER,
        "requestCorrection",
        ZERO,
        &RequestCorrection {
            delivery: a,
            reason: [3; 32],
        },
    )
    .unwrap();
    assert_rejected(
        f.call(
            SPECIALIST,
            "submitDelivery",
            ZERO,
            &SubmitDelivery {
                id,
                expected_agreement: a.agreement,
                previous_delivery: Some(a.content),
                content: a.content,
            },
        )
        .unwrap_err(),
        ContractError::InvalidDelivery,
    );
    let b = deliver(&mut f, id, [2; 32]);
    assert!(work(&f, id).latest_delivery.unwrap().review_ends.unwrap() > until);
    let first = f
        .view::<Option<VersionedDelivery>>(
            "viewDelivery",
            &DeliveryKey {
                id,
                content: a.content,
            },
        )
        .unwrap()
        .unwrap();
    assert_eq!(first.correction, Some([3; 32]));
    assert_eq!(first.delivery.review_ends, Some(until));
    let second = f
        .view::<Option<VersionedDelivery>>(
            "viewDelivery",
            &DeliveryKey {
                id,
                content: b.content,
            },
        )
        .unwrap()
        .unwrap();
    assert_eq!(second.previous, Some(a.content));
    assert_rejected(
        f.call(BUYER, "acceptDelivery", ZERO, &a).unwrap_err(),
        ContractError::InvalidDelivery,
    );
    assert_rejected(
        f.call(
            BUYER,
            "requestCorrection",
            ZERO,
            &RequestCorrection {
                delivery: b,
                reason: [3; 32],
            },
        )
        .unwrap_err(),
        ContractError::InvalidDelivery,
    );
    later(&mut f, 60_001);
    assert_eq!(balance(&f, id, SPECIALIST), ZERO);
    assert_rejected(
        f.call(OTHER_BUYER, "acceptDelivery", ZERO, &b).unwrap_err(),
        ContractError::Unauthorized,
    );
    let reserved = f.balance();
    f.call(BUYER, "acceptDelivery", ZERO, &b).unwrap();
    assert_eq!(work(&f, id).outcome, Some(WorkOutcome::Accepted));
    assert_eq!(f.request(id).reserves.work, ZERO);
    assert_eq!(f.balance(), reserved);
    assert_eq!(balance(&f, id, SPECIALIST), WORK + SPECIALIST_DEPOSIT);
    assert_eq!(balance(&f, id, BUYER), BUYER_DEPOSIT);
    f.call(SPECIALIST, "withdraw", ZERO, &id).unwrap();
    assert_rejected(
        f.call(SPECIALIST, "withdraw", ZERO, &id).unwrap_err(),
        ContractError::NothingClaimable,
    );
    f.call(BUYER, "withdraw", ZERO, &id).unwrap();
    assert_eq!(f.balance(), ZERO);
    let ledger: ClaimBalance = f
        .view(
            "viewClaimBalance",
            &ClaimKey {
                id,
                account: SPECIALIST,
            },
        )
        .unwrap();
    assert_eq!(ledger.credited, WORK + SPECIALIST_DEPOSIT);
    assert_eq!(ledger.withdrawn, ledger.credited);
}

#[test]
fn amendment_atomic_capacity_and_exact_surcharge() {
    let (mut f, id) = booking();
    f.set_day(FIRST_DAY + 1, 60);
    let old = work(&f, id);
    let mut invoice = ChangeInvoice {
        id,
        agreement: old.agreement,
        expected_sequence: 0,
        document: [22; 32],
        remaining_minutes: 60,
        added_minutes: 120,
        surcharge: c(200),
        first_day: FIRST_DAY,
        last_day: FIRST_DAY + 1,
        deadline: start_of(FIRST_DAY + 2),
        overtime: vec![Overtime {
            day: FIRST_DAY + 1,
            minutes: 60,
        }],
    };
    let hash = f
        .call(SPECIALIST, "proposeChange", ZERO, &invoice)
        .unwrap()
        .parse_return_value()
        .unwrap();
    let reference = InvoiceRef {
        id,
        agreement: old.agreement,
        invoice: hash,
    };
    let original = f.request(id);
    f.set_day(FIRST_DAY + 1, 0);
    assert_rejected(
        f.call(BUYER, "approveChange", c(200), &reference)
            .unwrap_err(),
        ContractError::InsufficientCapacity,
    );
    assert_eq!(f.request(id), original);
    assert_eq!(f.day(FIRST_DAY).reserved_minutes, 60);
    f.set_day(FIRST_DAY + 1, 60);
    assert_rejected(
        f.call(BUYER, "approveChange", c(201), &reference)
            .unwrap_err(),
        ContractError::WrongAmount,
    );
    f.call(BUYER, "approveChange", c(200), &reference).unwrap();
    let current = work(&f, id);
    assert_eq!(
        (current.minutes, current.price, current.agreement),
        (180, WORK + c(200), hash)
    );
    assert_eq!(f.request(id).reserves.work, WORK + c(200));
    assert_eq!(f.request(id).reserves.buyer, BUYER_DEPOSIT);
    assert_rejected(
        f.call(BUYER, "approveChange", c(200), &reference)
            .unwrap_err(),
        ContractError::TermsMismatch,
    );
    invoice.agreement = hash;
    invoice.expected_sequence = 1;
    invoice.remaining_minutes = 60;
    invoice.added_minutes = 0;
    invoice.surcharge = ZERO;
    invoice.overtime.clear();
    invoice.deadline = start_of(FIRST_DAY + 3);
    invoice.last_day = FIRST_DAY + 2;
    let free = f
        .call(SPECIALIST, "proposeChange", ZERO, &invoice)
        .unwrap()
        .parse_return_value()
        .unwrap();
    f.call(
        BUYER,
        "approveChange",
        ZERO,
        &InvoiceRef {
            id,
            agreement: hash,
            invoice: free,
        },
    )
    .unwrap();
    assert_eq!(work(&f, id).price, current.price);
    assert_eq!(work(&f, id).completed_minutes, 120);
}

#[test]
fn economic_ruling_accounts_only_for_actual_reports_and_compensation() {
    let (mut f, id) = booking();
    let key = open(&mut f, id, SPECIALIST, DisputeGround::Performance, c(100));
    assert_rejected(
        f.call(OTHER_BUYER, "applyVerdict", ZERO, &id).unwrap_err(),
        ContractError::InvalidResolution,
    );
    report(&mut f, key, AuditAnswer::Yes);
    f.call(OTHER_BUYER, "applyVerdict", ZERO, &id).unwrap();
    assert_eq!(balance(&f, id, AUDITOR), c(700));
    assert_eq!(balance(&f, id, FALLBACK), ZERO);
    assert_eq!(
        balance(&f, id, SPECIALIST),
        WORK + SPECIALIST_DEPOSIT + c(100)
    );
    assert_eq!(balance(&f, id, BUYER), BUYER_DEPOSIT - c(800));
    assert_rejected(
        f.call(BUYER, "applyVerdict", ZERO, &id).unwrap_err(),
        ContractError::WrongWorkPhase,
    );
}

#[test]
fn silence_acceptance_closes_same_case_until_verdict_and_splits_actual_fees() {
    let mut f = Fixture::new();
    f.set_auditor(AUDITOR, 2, [701, 400, 1000]);
    f.set_day(FIRST_DAY, 60);
    let id = fund(&mut f, FIRST_DAY, 60);
    f.confirm(&f.confirm_params(id, 1));
    let d = deliver(&mut f, id, [55; 32]);
    later(&mut f, 60_000);
    let key = open(&mut f, id, SPECIALIST, DisputeGround::Silence, ZERO);
    report(&mut f, key, AuditAnswer::Insufficient);
    f.call(BUYER, "acceptDelivery", ZERO, &d).unwrap();
    assert!(matches!(
        audit_view::<Option<AuditCase>>(&f, "viewCase", &key)
            .unwrap()
            .phase,
        CasePhase::Settled(_)
    ));
    assert_eq!(balance(&f, id, BUYER), BUYER_DEPOSIT - c(350));
    assert_eq!(
        balance(&f, id, SPECIALIST),
        WORK + SPECIALIST_DEPOSIT - c(351)
    );
    assert_eq!(balance(&f, id, AUDITOR), c(701));
    assert!(!audit_updates(
        &mut f,
        AUDITOR,
        "submitReview",
        &SubmitReview {
            key,
            round: ReviewRound::Repeat,
            answer: AuditAnswer::Yes,
            report: [87; 32]
        }
    ));
    assert_eq!(work(&f, id).outcome, Some(WorkOutcome::LateAcceptance));

    let (mut g, other) = booking();
    let d = deliver(&mut g, other, [56; 32]);
    later(&mut g, 60_000);
    let perf = open(&mut g, other, SPECIALIST, DisputeGround::Performance, ZERO);
    assert_rejected(
        g.call(BUYER, "acceptDelivery", ZERO, &d).unwrap_err(),
        ContractError::WrongWorkPhase,
    );
    report(&mut g, perf, AuditAnswer::No);
    assert_rejected(
        g.call(BUYER, "acceptDelivery", ZERO, &d).unwrap_err(),
        ContractError::WrongWorkPhase,
    );
}

#[test]
fn unresolved_needs_joint_settlement_or_exact_replacement_within_remaining_budget() {
    let (mut f, id) = booking();
    let key = open(&mut f, id, BUYER, DisputeGround::Performance, c(10));
    report(&mut f, key, AuditAnswer::Insufficient);
    later(&mut f, WINDOWS.repeat_ms + WINDOWS.fallback_ms);
    let case = audit_view::<Option<AuditCase>>(&f, "viewCase", &key).unwrap();
    assert_eq!(case.phase, CasePhase::Unresolved);
    assert_eq!(f.request(id).reserves.work, WORK);

    f.set_auditor(OTHER_BUYER, 1, [0, 0, 10_000]);
    let mut choice = ReplacementConsent {
        key,
        expected_revision: 0,
        terms: ReplacementTerms {
            auditor: AuditorRef {
                account: OTHER_BUYER,
                revision: 1,
            },
            fee: c(10_000),
            window_ms: 60_000,
        },
    };
    assert!(!audit_updates(&mut f, BUYER, "agreeReplacement", &choice));
    f.set_auditor(OTHER_BUYER, 2, [0, 0, 550]);
    choice.terms.auditor.revision = 2;
    choice.terms.fee = c(550);
    assert!(audit_updates(&mut f, BUYER, "agreeReplacement", &choice));
    assert!(!audit_updates(
        &mut f,
        SPECIALIST,
        "agreeReplacement",
        &choice
    ));
    choice.expected_revision = 1;
    assert!(!audit_updates(&mut f, AUDITOR, "agreeReplacement", &choice));
    let different = ReplacementConsent {
        terms: ReplacementTerms {
            window_ms: 120_000,
            ..choice.terms
        },
        ..choice
    };
    assert!(audit_updates(
        &mut f,
        SPECIALIST,
        "agreeReplacement",
        &different
    ));
    assert!(audit_view::<ReplacementState>(&f, "viewReplacement", &key)
        .active
        .is_none());
    let same = ReplacementConsent {
        expected_revision: 2,
        ..different
    };
    assert!(audit_updates(&mut f, BUYER, "agreeReplacement", &same));
    let decision = SubmitFallback {
        key,
        decision: BinaryDecision::Yes,
        report: [65; 32],
    };
    assert!(!audit_updates(
        &mut f,
        FALLBACK,
        "submitFallback",
        &decision
    ));
    assert!(audit_updates(
        &mut f,
        OTHER_BUYER,
        "submitFallback",
        &decision
    ));
    f.call(BUYER, "applyVerdict", ZERO, &id).unwrap();
    assert_eq!(balance(&f, id, BUYER), WORK + BUYER_DEPOSIT + c(10));
    assert_eq!(balance(&f, id, SPECIALIST), SPECIALIST_DEPOSIT - c(1260));
    assert_eq!(balance(&f, id, AUDITOR), c(700));
    assert_eq!(balance(&f, id, OTHER_BUYER), c(550));
    assert_eq!(balance(&f, id, FALLBACK), ZERO);
}

#[test]
fn compromise_is_bilateral_and_balances_each_bucket() {
    let (mut f, id) = booking();
    f.set_auditor(AUDITOR, 2, [701, 400, 1000]);
    // The original signed panel quote still pays the first reviewer 700.
    let case = open(&mut f, id, SPECIALIST, DisputeGround::Performance, c(20));
    report(&mut f, case, AuditAnswer::Insufficient);
    let terms = WorkSettlement {
        id,
        case,
        agreement: work(&f, id).agreement,
        specialist_work: c(105_000),
        buyer_compensation_paid: c(4),
        specialist_compensation_paid: ZERO,
    };
    assert!(!audit_updates(
        &mut f,
        BUYER,
        "agreeSettlement",
        &CaseCommitment {
            key: case,
            digest: [100; 32]
        }
    ));
    assert_rejected(
        f.call(
            BUYER,
            "agreeWorkSettlement",
            ZERO,
            &WorkSettlement {
                specialist_work: WORK + c(1),
                ..terms
            },
        )
        .unwrap_err(),
        ContractError::InvalidResolution,
    );
    f.call(BUYER, "agreeWorkSettlement", ZERO, &terms).unwrap();
    assert_rejected(
        f.call(BUYER, "applySettlement", ZERO, &terms).unwrap_err(),
        ContractError::InvalidResolution,
    );
    f.call(SPECIALIST, "agreeWorkSettlement", ZERO, &terms)
        .unwrap();
    f.call(ISSUER, "applySettlement", ZERO, &terms).unwrap();
    assert_eq!(balance(&f, id, AUDITOR), c(700));
    assert_eq!(balance(&f, id, BUYER), c(215_000) + BUYER_DEPOSIT - c(354));
    assert_eq!(
        balance(&f, id, SPECIALIST),
        c(105_000) + SPECIALIST_DEPOSIT - c(346)
    );
}

#[test]
fn first_final_verdict_supersedes_late_acceptance_of_the_same_version() {
    let (mut f, id) = booking();
    let d = deliver(&mut f, id, [99; 32]);
    later(&mut f, 60_000);
    let key = open(&mut f, id, SPECIALIST, DisputeGround::Silence, ZERO);
    report(&mut f, key, AuditAnswer::No);
    let before = f.request(id).reserves;
    assert!(f.call(BUYER, "acceptDelivery", ZERO, &d).is_err());
    assert_eq!(balance(&f, id, SPECIALIST), ZERO);
    assert_eq!(f.request(id).reserves, before);
    assert_eq!(work(&f, id).phase, WorkPhase::Disputed);
    f.call(ISSUER, "applyVerdict", ZERO, &id).unwrap();
    assert_eq!(balance(&f, id, BUYER), WORK + BUYER_DEPOSIT);
    assert_eq!(balance(&f, id, SPECIALIST), SPECIALIST_DEPOSIT - c(700));
}

#[test]
fn either_party_can_offer_direct_settlement_only_other_owner_can_confirm_unchanged_state() {
    let (mut f, id) = booking();
    let terms = DirectSettlement {
        id,
        agreement: work(&f, id).agreement,
        expected_sequence: 0,
        specialist_work: c(1000),
        buyer_compensation_paid: ZERO,
        specialist_compensation_paid: ZERO,
    };
    let digest = f
        .call(BUYER, "proposeDirectSettlement", ZERO, &terms)
        .unwrap()
        .parse_return_value()
        .unwrap();
    let reference = SettlementRef {
        id,
        agreement: terms.agreement,
        digest,
    };
    assert_rejected(
        f.call(BUYER, "acceptDirectSettlement", ZERO, &reference)
            .unwrap_err(),
        ContractError::Unauthorized,
    );
    assert_rejected(
        f.call(OTHER_BUYER, "acceptDirectSettlement", ZERO, &reference)
            .unwrap_err(),
        ContractError::Unauthorized,
    );
    submit(&mut f, id, [100; 32]);
    assert_rejected(
        f.call(SPECIALIST, "acceptDirectSettlement", ZERO, &reference)
            .unwrap_err(),
        ContractError::InvalidResolution,
    );
    assert_rejected(
        f.call(BUYER, "proposeDirectSettlement", ZERO, &terms)
            .unwrap_err(),
        ContractError::InvalidResolution,
    );
    let digest = f
        .call(
            SPECIALIST,
            "proposeDirectSettlement",
            ZERO,
            &DirectSettlement {
                expected_sequence: 1,
                ..terms
            },
        )
        .unwrap()
        .parse_return_value()
        .unwrap();
    f.call(
        BUYER,
        "acceptDirectSettlement",
        ZERO,
        &SettlementRef {
            digest,
            ..reference
        },
    )
    .unwrap();
    assert_eq!(balance(&f, id, BUYER), WORK - c(1000) + BUYER_DEPOSIT);
    assert_eq!(balance(&f, id, SPECIALIST), c(1000) + SPECIALIST_DEPOSIT);
}

#[test]
fn work_policy_is_bound_at_funding_and_legacy_requests_keep_their_original_commitment() {
    let mut f = Fixture::new();
    f.set_day(FIRST_DAY, 120);
    let policy_document = [44; 32];
    let work_policy = policy();
    let legacy = f.submit(BUYER, 1, f.terms(FIRST_DAY, 60));
    let setting = CommittedWorkPolicy {
        id: legacy,
        policy_document,
        windows: WINDOWS,
        work_policy,
    };
    assert!(f
        .view::<Option<WorkRecord>>("viewWork", &legacy)
        .unwrap()
        .is_none());
    assert_rejected(
        f.call(ISSUER, "enableCommittedWork", ZERO, &setting)
            .unwrap_err(),
        ContractError::InvalidWorkPolicy,
    );
    let hash = Sha256::digest(work_policy_message(
        &policy_document,
        &WINDOWS,
        &work_policy,
    ))
    .into();
    let funded = f.submit(
        BUYER,
        2,
        Terms {
            policy_hash: hash,
            ..f.terms(FIRST_DAY, 60)
        },
    );
    f.confirm(&f.confirm_params(funded, 1));
    assert_rejected(
        f.call(
            OTHER_BUYER,
            "enableCommittedWork",
            ZERO,
            &CommittedWorkPolicy {
                id: funded,
                work_policy: WorkPolicy {
                    max_corrections: 7,
                    ..work_policy
                },
                ..setting
            },
        )
        .unwrap_err(),
        ContractError::InvalidWorkPolicy,
    );
    f.call(
        OTHER_BUYER,
        "enableCommittedWork",
        ZERO,
        &CommittedWorkPolicy {
            id: funded,
            ..setting
        },
    )
    .unwrap();
    assert_eq!(work(&f, funded).phase, WorkPhase::Working);
    let withdrawn = fund_with_salt(&mut f, 3);
    f.call(BUYER, "withdrawRequest", ZERO, &withdrawn).unwrap();
    assert_eq!(work(&f, withdrawn).phase, WorkPhase::Closed);
    assert_eq!(balance(&f, withdrawn, BUYER), ZERO);
}
fn fund_with_salt(f: &mut Fixture, salt: u8) -> Digest {
    let work_policy = policy();
    let document = [44; 32];
    let terms = Terms {
        policy_hash: Sha256::digest(work_policy_message(&document, &WINDOWS, &work_policy)).into(),
        ..f.terms(FIRST_DAY, 60)
    };
    let request = f.request_params(BUYER, salt, terms);
    let id = request.id;
    f.call(
        BUYER,
        "submitWorkRequest",
        INITIAL_PAYMENT,
        &SubmitWorkRequest {
            funding: SubmitAuditableRequest {
                request,
                policy_document: document,
                windows: WINDOWS,
            },
            work_policy,
        },
    )
    .unwrap();
    id
}
