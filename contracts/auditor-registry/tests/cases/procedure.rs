use super::*;

#[test]
fn case_authority_and_deadlines_apply_even_when_nobody_advances_the_case() {
    let mut registry = Registry::with_auditors();
    let consumer = registry.consumer();
    let open = request();
    let key = registry.open(consumer, &open);
    let response = CaseCommitment {
        key,
        digest: [77; 32],
    };
    assert_eq!(registry.case(key).phase, CasePhase::Response);
    assert!(registry
        .update(PUBLISHER, "respondCase", &response)
        .is_err());
    let receipt = registry
        .update(
            OTHER_PUBLISHER.get_alias_unchecked(3),
            "respondCase",
            &response,
        )
        .unwrap();
    registry.assert_event(&receipt, RegistryEvent::ResponseRecorded { key });
    assert!(registry
        .update(OTHER_PUBLISHER, "respondCase", &response)
        .is_err());
    assert_eq!(registry.case(key).response, Some(response.digest));
    advance(&mut registry, open.windows.response_ms - 1);
    assert!(registry
        .vote(key, AUDITOR_A, ReviewRound::First, AuditAnswer::Yes, 5)
        .is_err());
    advance(&mut registry, 1);
    assert_eq!(
        registry.case(key).phase,
        CasePhase::Panel(ReviewRound::First)
    );
    assert!(registry
        .update(OTHER_PUBLISHER, "respondCase", &response)
        .is_err());
    assert!(registry
        .vote(key, PUBLISHER, ReviewRound::First, AuditAnswer::Yes, 5)
        .is_err());
    assert!(registry
        .vote(key, FALLBACK, ReviewRound::First, AuditAnswer::Yes, 5)
        .is_err());
    rejected(
        registry.vote(key, AUDITOR_A, ReviewRound::First, AuditAnswer::Yes, 0),
        RegistryError::InvalidCase,
    );
    let invalid = SubmitReview {
        key,
        round: ReviewRound::First,
        answer: AuditAnswer::Yes,
        report: [99; 32],
    };
    rejected(
        registry.call_as_consumer(consumer, "submitReview", &invalid),
        RegistryError::Unauthorized,
    );
    assert_eq!(report(&registry, key, ReviewRound::First, AUDITOR_A), None);
    registry
        .vote(key, AUDITOR_A, ReviewRound::First, AuditAnswer::Yes, 5)
        .unwrap();
    advance(&mut registry, open.windows.first_ms);
    assert!(registry
        .vote(key, AUDITOR_B, ReviewRound::First, AuditAnswer::Yes, 6)
        .is_err());
    assert_eq!(
        registry.case(key).phase,
        CasePhase::Panel(ReviewRound::Repeat)
    );
    registry
        .vote(key, AUDITOR_B, ReviewRound::Repeat, AuditAnswer::Yes, 6)
        .unwrap();
    assert_eq!(
        registry.verdict(key),
        None,
        "first-round votes cannot complete a repeat-round majority"
    );
    advance(&mut registry, open.windows.repeat_ms);
    assert_eq!(registry.case(key).phase, CasePhase::Fallback);
    assert!(registry
        .vote(key, AUDITOR_C, ReviewRound::Repeat, AuditAnswer::Yes, 7)
        .is_err());
    advance(&mut registry, open.windows.fallback_ms);
    assert!(registry
        .fallback(key, FALLBACK, BinaryDecision::No, 8)
        .is_err());
    assert_eq!(registry.case(key).phase, CasePhase::Unresolved);
    assert_eq!(registry.verdict(key), None);
    let agreement = CaseCommitment {
        key,
        digest: [88; 32],
    };
    registry
        .update(PUBLISHER, "agreeSettlement", &agreement)
        .unwrap();
    registry
        .update(OTHER_PUBLISHER, "agreeSettlement", &agreement)
        .unwrap();
    assert_eq!(
        registry.case(key).phase,
        CasePhase::Settled(agreement.digest)
    );
    assert_eq!(registry.verdict(key), None);
}

#[test]
fn only_matching_commitments_from_both_parties_settle_a_case_without_a_verdict() {
    let mut registry = Registry::with_auditors();
    let consumer = registry.consumer();
    let key = registry.open(consumer, &request());
    let proposal = CaseCommitment {
        key,
        digest: [29; 32],
    };
    let revised = CaseCommitment {
        key,
        digest: [30; 32],
    };
    rejected(
        registry.update(AUDITOR_A, "agreeSettlement", &proposal),
        RegistryError::Unauthorized,
    );
    registry
        .update(PUBLISHER, "agreeSettlement", &proposal)
        .unwrap();
    // An alias of the same party cannot provide the counterparty's agreement.
    registry
        .update(
            PUBLISHER.get_alias_unchecked(9),
            "agreeSettlement",
            &proposal,
        )
        .unwrap();
    rejected(
        registry.update(OTHER_PUBLISHER, "withdrawSettlement", &key),
        RegistryError::Unauthorized,
    );
    registry
        .update(PUBLISHER, "withdrawSettlement", &key)
        .unwrap();
    assert_eq!(registry.case(key).settlement_offer, None);
    registry
        .update(OTHER_PUBLISHER, "agreeSettlement", &proposal)
        .unwrap();
    assert_eq!(
        registry.case(key).settlement_offer,
        Some(SettlementOffer {
            proposer: OTHER_PUBLISHER,
            digest: proposal.digest
        })
    );
    assert_eq!(registry.case(key).phase, CasePhase::Response);
    registry
        .update(OTHER_PUBLISHER, "agreeSettlement", &revised)
        .unwrap();
    assert_eq!(registry.case(key).phase, CasePhase::Response);
    registry
        .update(PUBLISHER, "agreeSettlement", &revised)
        .unwrap();
    assert_eq!(registry.case(key).phase, CasePhase::Settled(revised.digest));
    advance(&mut registry, 2000);
    assert_eq!(registry.case(key).phase, CasePhase::Settled(revised.digest));
    assert_eq!(registry.verdict(key), None);
    assert_eq!(registry.case(key).fallback_report, None);
    assert!(registry
        .fallback(key, FALLBACK, BinaryDecision::Yes, 90)
        .is_err());
}

#[test]
fn opening_validates_the_panel_and_procedure_before_a_case_id_is_used() {
    let mut registry = Registry::with_auditors();
    let consumer = registry.consumer();
    let valid = request();
    let key = CaseKey {
        consumer,
        id: valid.id,
    };
    let mut invalid = Vec::new();
    for panel in [
        AuditPanel {
            members: vec![],
            ..valid.panel.clone()
        },
        AuditPanel {
            threshold: 1,
            ..valid.panel.clone()
        },
        AuditPanel {
            members: vec![AUDITOR_A, AUDITOR_A.get_alias_unchecked(91)],
            ..valid.panel.clone()
        },
        AuditPanel {
            fallback: AUDITOR_A,
            ..valid.panel.clone()
        },
    ] {
        invalid.push(OpenCase {
            panel,
            ..valid.clone()
        });
    }
    invalid.extend([
        OpenCase {
            respondent: PUBLISHER.get_alias_unchecked(2),
            ..valid.clone()
        },
        OpenCase {
            question: [0; 32],
            ..valid.clone()
        },
        OpenCase {
            evidence: [0; 32],
            ..valid.clone()
        },
        OpenCase {
            windows: AuditWindows {
                response_ms: 0,
                ..valid.windows
            },
            ..valid.clone()
        },
        OpenCase {
            windows: AuditWindows {
                first_ms: u64::MAX,
                ..valid.windows
            },
            ..valid.clone()
        },
    ]);
    for bad in invalid {
        assert!(registry
            .call_as_consumer(consumer, "openCase", &bad)
            .is_err());
        assert_eq!(
            registry
                .view::<Option<AuditCase>>("viewCase", &key)
                .unwrap(),
            None
        );
    }
    let mut unregistered = valid.clone();
    unregistered.panel.members[0] = account(93);
    rejected(
        registry.call_as_consumer(consumer, "openCase", &unregistered),
        RegistryError::UnknownAuditor,
    );
    let key = registry.open(consumer, &valid);
    let stored = registry.case(key);
    assert_eq!(stored.subject, valid.subject);
    assert_eq!(stored.evidence, valid.evidence);
    assert_eq!(stored.panel.members, vec![AUDITOR_B, AUDITOR_A, AUDITOR_C]);
}
