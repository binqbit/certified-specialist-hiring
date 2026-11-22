#[allow(dead_code)]
mod common;

use auditor_interface::{
    AuditAnswer, AuditCase, AuditVerdict, AuditWindows, AuditorTerms, BinaryDecision,
    CaseCommitment, CaseKey, FeeSchedule, ReviewRound, SubmitReview, VerdictSource,
};
use common::*;
use concordium_smart_contract_testing::{
    AccountAddress, Address, Amount, ContractAddress, ContractInvokeError, Duration, Energy,
};
use concordium_std::{Deserial, Serial};
use marketplace::{
    audit_case_message, audit_policy_message, ContractError, Digest, OpenBookingAudit, Terms,
};
use sha2::{Digest as _, Sha256};

const POLICY_DOCUMENT: Digest = [0x14; 32];
const WINDOWS: AuditWindows = AuditWindows {
    response_ms: 86_400_000,
    first_ms: 172_800_000,
    repeat_ms: 259_200_000,
    fallback_ms: 345_600_000,
};

fn agreed_terms(f: &Fixture) -> Terms {
    // Encode independently so changing field order or a duration's unit breaks the test.
    let mut hash = Sha256::new()
        .chain_update(b"CSH:audit-policy:v1")
        .chain_update(POLICY_DOCUMENT);
    for ms in [
        WINDOWS.response_ms,
        WINDOWS.first_ms,
        WINDOWS.repeat_ms,
        WINDOWS.fallback_ms,
    ] {
        hash.update(ms.to_le_bytes());
    }
    let policy_hash: Digest = hash.finalize().into();
    assert_eq!(
        Sha256::digest(audit_policy_message(&POLICY_DOCUMENT, &WINDOWS)).as_slice(),
        policy_hash
    );
    Terms {
        policy_hash,
        ..f.terms(FIRST_DAY, 60)
    }
}

fn opening(id: Digest) -> OpenBookingAudit {
    OpenBookingAudit {
        id,
        question: [0x42; 32],
        evidence: [0x43; 32],
        policy_document: POLICY_DOCUMENT,
        windows: WINDOWS,
    }
}

fn open_case(
    f: &mut Fixture,
    actor: AccountAddress,
    input: &OpenBookingAudit,
) -> Result<CaseKey, ContractInvokeError> {
    f.call(actor, "openAuditCase", Amount::zero(), input)
        .map(|receipt| {
            receipt
                .parse_return_value()
                .expect("decode the audit case key")
        })
}

fn expected_key(consumer: ContractAddress, booking: Digest, question: Digest) -> CaseKey {
    let id: Digest = Sha256::new()
        .chain_update(b"CSH:audit-case:v1")
        .chain_update(booking)
        .chain_update(question)
        .finalize()
        .into();
    assert_eq!(
        Sha256::digest(audit_case_message(&booking, &question)).as_slice(),
        id
    );
    CaseKey { consumer, id }
}

fn audit_view<T: Deserial>(f: &Fixture, name: &str, key: &impl Serial) -> T {
    f.chain
        .contract_invoke(
            BUYER,
            Address::Account(BUYER),
            Energy::from(500_000),
            payload(
                f.config.auditor_registry,
                &format!("auditor_registry.{name}"),
                Amount::zero(),
                key,
            ),
        )
        .unwrap()
        .parse_return_value()
        .unwrap()
}

#[test]
fn invalid_audit_terms_are_rejected_before_the_buyer_funds_the_request() {
    let mut f = Fixture::new();
    f.set_day(FIRST_DAY, 60);
    let booked_terms = agreed_terms(&f);
    let day_before = f.day(FIRST_DAY);
    for (windows, document) in [
        (
            AuditWindows {
                response_ms: 0,
                ..WINDOWS
            },
            POLICY_DOCUMENT,
        ),
        (
            AuditWindows {
                fallback_ms: u64::MAX,
                ..WINDOWS
            },
            POLICY_DOCUMENT,
        ),
        (WINDOWS, [0; 32]),
    ] {
        let terms = Terms {
            policy_hash: Sha256::digest(audit_policy_message(&document, &windows)).into(),
            ..booked_terms
        };
        let request = f.request_params(BUYER, 9, terms);
        let id = request.id;
        let input = marketplace::SubmitAuditableRequest {
            request,
            policy_document: document,
            windows,
        };
        assert_rejected(
            f.call(BUYER, "submitAuditableRequest", INITIAL_PAYMENT, &input)
                .unwrap_err(),
            ContractError::AuditPolicyMismatch,
        );
        assert_rejected(
            f.view::<marketplace::Request>("viewRequest", &id)
                .unwrap_err(),
            ContractError::RequestNotFound,
        );
        assert_eq!(f.balance(), Amount::zero());
        assert_eq!(f.day(FIRST_DAY), day_before);
    }
}

#[test]
fn only_confirmed_parties_can_open_with_the_agreed_audit_policy() {
    let mut f = Fixture::new();
    f.set_day(FIRST_DAY, 120);
    let terms = agreed_terms(&f);
    let id = f.submit(BUYER, 1, terms);
    let input = opening(id);
    assert_rejected(
        open_case(&mut f, BUYER, &input).unwrap_err(),
        ContractError::NotConfirmed,
    );
    let withdrawn = f.submit(BUYER, 2, terms);
    f.call(BUYER, "withdrawRequest", Amount::zero(), &withdrawn)
        .unwrap();
    assert_rejected(
        open_case(&mut f, SPECIALIST, &opening(withdrawn)).unwrap_err(),
        ContractError::NotConfirmed,
    );
    assert_eq!(f.balance(), INITIAL_PAYMENT);
    f.confirm(&f.confirm_params(id, 1));
    let booked = f.request(id);
    let reserved = f.balance();
    let day = f.day(FIRST_DAY);
    assert_rejected(
        open_case(&mut f, OTHER_BUYER, &input).unwrap_err(),
        ContractError::Unauthorized,
    );
    for mismatched in [
        OpenBookingAudit {
            policy_document: [0x15; 32],
            ..input
        },
        OpenBookingAudit {
            windows: AuditWindows {
                first_ms: WINDOWS.first_ms - 1,
                ..WINDOWS
            },
            ..input
        },
    ] {
        assert_rejected(
            open_case(&mut f, BUYER, &mismatched).unwrap_err(),
            ContractError::AuditPolicyMismatch,
        );
    }
    // A rejection by the pinned audit contract cannot leave a partially opened case.
    let empty_question = OpenBookingAudit {
        question: [0; 32],
        ..input
    };
    assert_rejected(
        open_case(&mut f, BUYER, &empty_question).unwrap_err(),
        ContractError::AuditCaseRejected,
    );
    let key = expected_key(f.address, id, input.question);
    assert_eq!(audit_view::<Option<AuditCase>>(&f, "viewCase", &key), None);
    assert_eq!(f.request(id), booked);
    assert_eq!(f.balance(), reserved);
    assert_eq!(f.day(FIRST_DAY), day);

    let registry_module = f.config.auditor_registry_module;
    let other_module = f.chain.contracts[&f.registry].module_reference;
    f.chain
        .contracts
        .get_mut(&f.config.auditor_registry)
        .unwrap()
        .module_reference = other_module;
    assert_rejected(
        open_case(&mut f, BUYER, &input).unwrap_err(),
        ContractError::AuditorRegistryUnavailable,
    );
    f.chain
        .contracts
        .get_mut(&f.config.auditor_registry)
        .unwrap()
        .module_reference = registry_module;
    assert_eq!(audit_view::<Option<AuditCase>>(&f, "viewCase", &key), None);

    // Existing opaque policy hashes keep their meaning. One party cannot supply new time limits.
    let old = f.submit(BUYER, 3, f.terms(FIRST_DAY, 60));
    f.confirm(&f.confirm_params(old, 2));
    assert_rejected(
        open_case(&mut f, BUYER, &opening(old)).unwrap_err(),
        ContractError::AuditPolicyMismatch,
    );
}

#[test]
fn the_audit_contract_returns_the_verdict_for_the_originating_booking() {
    let mut f = Fixture::new();
    let first_market = f.address;
    let module = f.chain.contracts[&f.address].module_reference;
    let second_market = init_instance(&mut f.chain, module, "init_marketplace", &f.config);

    // Identical bookings on two independent consumers intentionally produce the same request ID.
    let mut bookings = vec![];
    for market in [first_market, second_market] {
        f.address = market;
        if market == second_market {
            let policy = f.policy.clone();
            f.call(ISSUER, "publishQualification", Amount::zero(), &policy)
                .unwrap();
            f.set_offer(1, true);
        }
        f.set_day(FIRST_DAY, 60);
        let request = f.request_params(BUYER, 1, agreed_terms(&f));
        let id = request.id;
        let funding = marketplace::SubmitAuditableRequest {
            request,
            policy_document: POLICY_DOCUMENT,
            windows: WINDOWS,
        };
        f.call(BUYER, "submitAuditableRequest", INITIAL_PAYMENT, &funding)
            .unwrap();
        f.confirm(&f.confirm_params(id, 1));
        bookings.push(f.request(id));
    }
    assert_eq!(bookings[0], bookings[1]);

    f.registry_call(
        AUDITOR,
        "setAuditor",
        &AuditorTerms {
            revision: 2,
            fees: FeeSchedule {
                first_round: Amount::zero(),
                repeat_round: Amount::zero(),
                fallback: Amount::zero(),
            },
            terms_hash: [0x47; 32],
            active: false,
        },
    );
    f.publish_list(
        auditor_interface::ListRef {
            revision: 2,
            ..LIST
        },
        vec![FALLBACK],
    );
    let id = f.request_params(BUYER, 1, bookings[0].terms).id;
    let mut keys = vec![];
    for (market, claimant, respondent) in [
        (first_market, BUYER, SPECIALIST),
        (second_market, SPECIALIST, BUYER),
    ] {
        f.address = market;
        let open = opening(id);
        let key = open_case(&mut f, claimant.get_alias_unchecked(7), &open).unwrap();
        assert_eq!(key, expected_key(market, id, open.question));
        let case = audit_view::<Option<AuditCase>>(&f, "viewCase", &key).unwrap();
        assert_eq!(case.subject, bookings[0].terms_digest);
        assert_eq!((case.claimant, case.respondent), (claimant, respondent));
        assert_eq!(
            (case.question, case.evidence),
            (open.question, open.evidence)
        );
        assert_eq!(case.windows, WINDOWS);
        assert_eq!(case.panel.members, [AUDITOR]);
        assert_eq!(case.panel.threshold, 1);
        assert_eq!(case.panel.fallback, FALLBACK);
        assert_eq!(
            audit_view::<Option<AuditVerdict>>(&f, "viewVerdict", &key),
            None
        );
        assert_eq!(f.request(id), bookings[0]);
        keys.push(key);
    }

    f.registry_call(
        SPECIALIST,
        "respondCase",
        &CaseCommitment {
            key: keys[0],
            digest: [0x55; 32],
        },
    );
    f.chain
        .tick_block_time(Duration::from_millis(WINDOWS.response_ms))
        .unwrap();
    f.registry_call(
        AUDITOR,
        "submitReview",
        &SubmitReview {
            key: keys[0],
            round: ReviewRound::First,
            answer: AuditAnswer::Yes,
            report: [0x56; 32],
        },
    );
    assert_eq!(
        audit_view::<Option<AuditVerdict>>(&f, "viewVerdict", &keys[0]),
        Some(AuditVerdict {
            key: keys[0],
            subject: bookings[0].terms_digest,
            question: [0x42; 32],
            decision: BinaryDecision::Yes,
            source: VerdictSource::Panel(ReviewRound::First),
        })
    );
    assert_eq!(
        audit_view::<Option<AuditVerdict>>(&f, "viewVerdict", &keys[1]),
        None
    );
    assert_eq!(
        f.chain.contract_balance(f.config.auditor_registry),
        Some(Amount::zero())
    );
    for market in [first_market, second_market] {
        f.address = market;
        assert_eq!(f.balance(), INITIAL_PAYMENT + SPECIALIST_DEPOSIT);
        assert_eq!(f.request(id), bookings[0]);
    }
}

#[test]
fn case_identity_binds_each_question_to_its_booking() {
    let mut f = Fixture::new();
    f.set_day(FIRST_DAY, 120);
    let terms = agreed_terms(&f);
    let first = f.submit(BUYER, 1, terms);
    let second = f.submit(BUYER, 2, terms);
    f.confirm(&f.confirm_params(first, 1));
    f.confirm(&f.confirm_params(second, 2));
    let open = opening(first);
    let first_key = open_case(&mut f, BUYER, &open).unwrap();
    let first_case = audit_view::<Option<AuditCase>>(&f, "viewCase", &first_key).unwrap();
    let other_evidence = OpenBookingAudit {
        evidence: [0x45; 32],
        ..open
    };
    assert_rejected(
        open_case(&mut f, SPECIALIST, &other_evidence).unwrap_err(),
        ContractError::AuditCaseRejected,
    );
    let other_question = OpenBookingAudit {
        question: [0x46; 32],
        ..open
    };
    let second_question_key = open_case(&mut f, SPECIALIST, &other_question).unwrap();
    let other_booking_key = open_case(&mut f, BUYER, &opening(second)).unwrap();
    assert_eq!(first_key, expected_key(f.address, first, open.question));
    assert_eq!(
        second_question_key,
        expected_key(f.address, first, other_question.question)
    );
    assert_eq!(
        other_booking_key,
        expected_key(f.address, second, open.question)
    );
    assert_ne!(first_key, second_question_key);
    assert_ne!(first_key, other_booking_key);
    assert_eq!(
        audit_view::<Option<AuditCase>>(&f, "viewCase", &first_key),
        Some(first_case)
    );
    assert_eq!(
        f.balance(),
        (INITIAL_PAYMENT + SPECIALIST_DEPOSIT) + (INITIAL_PAYMENT + SPECIALIST_DEPOSIT)
    );
}
