use super::*;

#[test]
fn consumers_can_reuse_case_ids_without_sharing_questions_votes_or_verdicts() {
    let mut registry = Registry::with_auditors();
    let first = registry.consumer();
    let second = registry.consumer();
    let open = request();
    let key = CaseKey {
        consumer: first,
        id: open.id,
    };
    assert!(registry
        .view::<Option<AuditCase>>("viewCase", &key)
        .unwrap()
        .is_none());
    assert_eq!(registry.verdict(key), None);
    rejected(
        registry.update(PUBLISHER, "openCase", &open),
        AuditError::Unauthorized,
    );
    registry.open(first, &open);
    let another = OpenCase {
        question: [50; 32],
        ..request()
    };
    rejected(
        registry.call_as_consumer(first, "openCase", &another),
        AuditError::CaseExists,
    );
    let other = registry.open(second, &another);
    assert_eq!(registry.case(key).question, open.question);
    assert_eq!(registry.case(other).question, another.question);

    // New registration terms cannot change whom the consumer assigned to an existing case.
    registry
        .update(
            AUDITOR_A,
            "setAuditor",
            &AuditorTerms {
                active: false,
                ..terms(2, 50)
            },
        )
        .unwrap();
    advance(&mut registry, open.windows.response_ms);
    use AuditAnswer::{No, Yes};
    use ReviewRound::First;
    registry
        .vote(key, AUDITOR_A.get_alias_unchecked(7), First, Yes, 5)
        .unwrap();
    rejected(
        registry.vote(key, AUDITOR_A, First, No, 9),
        AuditError::DuplicateReview,
    );
    registry.vote(other, AUDITOR_A, First, No, 6).unwrap();
    assert_eq!(
        report(&registry, key, First, AUDITOR_A),
        Some(ReviewRecord {
            answer: Yes,
            report: [5; 32]
        })
    );
    assert_eq!(
        report(&registry, other, First, AUDITOR_A),
        Some(ReviewRecord {
            answer: No,
            report: [6; 32]
        })
    );
    assert_eq!(registry.verdict(key), None);
    registry.vote(key, AUDITOR_B, First, Yes, 7).unwrap();
    assert_eq!(
        registry.verdict(key),
        Some(AuditVerdict {
            key,
            subject: open.subject,
            question: open.question,
            decision: BinaryDecision::Yes,
            source: VerdictSource::Panel(First)
        })
    );
    assert_eq!(registry.verdict(other), None);
    registry.vote(other, AUDITOR_B, First, No, 8).unwrap();
    assert_eq!(
        registry.verdict(other),
        Some(AuditVerdict {
            key: other,
            subject: another.subject,
            question: another.question,
            decision: BinaryDecision::No,
            source: VerdictSource::Panel(First)
        })
    );
    let decided = registry.case(key);
    assert!(registry.vote(key, AUDITOR_C, First, No, 9).is_err());
    assert!(registry
        .fallback(key, FALLBACK, BinaryDecision::No, 10)
        .is_err());
    assert!(registry
        .update(
            PUBLISHER,
            "agreeSettlement",
            &CaseCommitment {
                key,
                digest: [20; 32]
            }
        )
        .is_err());
    advance(&mut registry, 1000);
    assert_eq!(registry.case(key), decided);
}

#[test]
fn both_panel_rounds_keep_all_reports_and_only_the_named_fallback_can_break_a_deadlock() {
    let mut registry = Registry::with_auditors();
    let consumer = registry.consumer();
    let extra = [account(70), account(71)];
    for auditor in extra {
        registry
            .chain
            .create_account(Account::new(auditor, Amount::from_ccd(100)));
        registry
            .update(auditor, "setAuditor", &terms(1, 10))
            .unwrap();
    }
    let mut open = request();
    open.panel.members.extend(extra);
    open.panel.threshold = 4;
    let key = registry.open(consumer, &open);
    advance(&mut registry, open.windows.response_ms);

    for round in [ReviewRound::First, ReviewRound::Repeat] {
        assert_eq!(registry.case(key).phase, CasePhase::Panel(round));
        assert!(registry
            .fallback(key, FALLBACK, BinaryDecision::Yes, 19)
            .is_err());
        let votes = [
            AuditAnswer::Yes,
            AuditAnswer::Yes,
            AuditAnswer::Yes,
            AuditAnswer::No,
            AuditAnswer::Insufficient,
        ];
        for (index, (&auditor, &answer)) in open.panel.members.iter().zip(&votes).enumerate() {
            let digest = index as u8 + if round == ReviewRound::First { 10 } else { 20 };
            registry.vote(key, auditor, round, answer, digest).unwrap();
        }
        assert_eq!(registry.verdict(key), None);
    }
    for (round, digest) in [(ReviewRound::First, 14), (ReviewRound::Repeat, 24)] {
        assert_eq!(
            report(&registry, key, round, extra[1]),
            Some(ReviewRecord {
                answer: AuditAnswer::Insufficient,
                report: [digest; 32]
            })
        );
    }
    assert_eq!(registry.case(key).phase, CasePhase::Fallback);
    assert!(registry
        .fallback(key, AUDITOR_C, BinaryDecision::No, 33)
        .is_err());
    let decision = BinaryDecision::Yes;
    let final_receipt = registry
        .fallback(key, FALLBACK.get_alias_unchecked(9), decision, 34)
        .unwrap();
    let verdict = AuditVerdict {
        key,
        subject: open.subject,
        question: open.question,
        decision,
        source: VerdictSource::Fallback(FALLBACK),
    };
    registry.assert_event(&final_receipt, AuditEvent::VerdictIssued { verdict });
    assert_eq!(registry.verdict(key), Some(verdict));
    assert_eq!(registry.case(key).fallback_report, Some([34; 32]));
    let tally = RoundTally {
        yes: 3,
        no: 1,
        insufficient: 1,
    };
    assert_eq!(registry.case(key).first, tally);
    assert_eq!(registry.case(key).repeat, tally);
    assert!(registry
        .fallback(key, FALLBACK, BinaryDecision::No, 35)
        .is_err());
    assert_eq!(
        registry.chain.contract_balance(registry.address),
        Some(Amount::zero())
    );
}

#[test]
fn repeat_round_can_reach_its_own_threshold_after_first_round_expires() {
    let mut registry = Registry::with_auditors();
    let consumer = registry.consumer();
    let open = request();
    let key = registry.open(consumer, &open);
    advance(
        &mut registry,
        open.windows.response_ms + open.windows.first_ms,
    );
    assert_eq!(
        registry.case(key).phase,
        CasePhase::Panel(ReviewRound::Repeat)
    );
    for (member, digest) in [(AUDITOR_A, 1), (AUDITOR_C, 3)] {
        registry
            .vote(key, member, ReviewRound::Repeat, AuditAnswer::No, digest)
            .unwrap();
    }
    let verdict = AuditVerdict {
        key,
        subject: open.subject,
        question: open.question,
        decision: BinaryDecision::No,
        source: VerdictSource::Panel(ReviewRound::Repeat),
    };
    assert_eq!(registry.verdict(key), Some(verdict));
    let result = registry.case(key);
    assert_eq!(result.phase, CasePhase::Decided(verdict));
    assert_eq!(result.first, RoundTally::default());
    assert_eq!(
        result.repeat,
        RoundTally {
            yes: 0,
            no: 2,
            insufficient: 0
        }
    );
    assert_eq!(result.fallback_report, None);
    assert!(registry
        .fallback(key, FALLBACK, BinaryDecision::Yes, 4)
        .is_err());
}

#[test]
fn replacement_consent_expires_with_new_auditor_terms_and_can_be_withdrawn() {
    let mut registry = Registry::with_auditors();
    let app = registry.consumer();
    let key = registry.open(app, &request());
    let candidate = account(7);
    registry
        .chain
        .create_account(Account::new(candidate, Amount::from_ccd(100)));
    let tariff = terms(1, 9);
    registry.update(candidate, "setAuditor", &tariff).unwrap();
    let mut consent = ReplacementConsent {
        key,
        expected_revision: 0,
        terms: ReplacementTerms {
            auditor: AuditorRef {
                account: candidate,
                revision: 1,
            },
            fee: tariff.fees.fallback,
            window_ms: 40,
        },
    };
    rejected(
        registry.update(PUBLISHER, "agreeReplacement", &consent),
        AuditError::WrongPhase,
    );
    advance(&mut registry, 1000);
    registry
        .update(PUBLISHER, "agreeReplacement", &consent)
        .unwrap();
    let withdraw = ReplacementRef {
        key,
        expected_revision: 1,
    };
    rejected(
        registry.update(OTHER_PUBLISHER, "withdrawReplacement", &withdraw),
        AuditError::Unauthorized,
    );
    registry
        .update(PUBLISHER, "withdrawReplacement", &withdraw)
        .unwrap();
    consent.expected_revision = 2;
    registry
        .update(PUBLISHER, "agreeReplacement", &consent)
        .unwrap();
    registry
        .update(candidate, "setAuditor", &terms(2, 11))
        .unwrap();
    consent.expected_revision = 3;
    rejected(
        registry.update(OTHER_PUBLISHER, "agreeReplacement", &consent),
        AuditError::InvalidRevision,
    );
    consent.terms.auditor.revision = 2;
    consent.terms.fee = terms(2, 11).fees.fallback;
    registry
        .update(OTHER_PUBLISHER, "agreeReplacement", &consent)
        .unwrap();
    consent.expected_revision = 4;
    registry
        .update(PUBLISHER, "agreeReplacement", &consent)
        .unwrap();
    advance(&mut registry, 40);
    assert_eq!(registry.case(key).phase, CasePhase::Unresolved);
    rejected(
        registry.fallback(key, candidate, BinaryDecision::Yes, 80),
        AuditError::WrongPhase,
    );
    consent.expected_revision = 5;
    rejected(
        registry.update(PUBLISHER, "agreeReplacement", &consent),
        AuditError::InvalidPanel,
    );
}
