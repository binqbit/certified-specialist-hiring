use super::*;
use auditor_interface::{
    AuditPanel, AuditWindows, AuditorRef, CaseKey, ReplacementOffer, ReplacementTerms, RoundTally,
};
use concordium_std::{ContractAddress, Timestamp};
use marketplace::{DisputeGround, WorkDispute};

fn account(n: u8) -> AccountAddress {
    AccountAddress([n; 32]).get_alias_unchecked(0)
}

struct CaseFiles {
    buyer: AccountAddress,
    specialist: AccountAddress,
    dispute: WorkDispute,
    case: AuditCase,
    replacement: ReplacementState,
}
impl CaseFiles {
    fn new() -> Self {
        let (buyer, specialist) = (account(1), account(2));
        let dispute = WorkDispute {
            key: CaseKey {
                consumer: ContractAddress::new(3, 0),
                id: [8; 32],
            },
            claimant: buyer,
            clause: [9; 32],
            question: [10; 32],
            ground: DisputeGround::Performance,
            delivery: Some([11; 32]),
            compensation: Amount::zero(),
        };
        let case = AuditCase {
            subject: [12; 32],
            question: dispute.question,
            evidence: [13; 32],
            claimant: buyer,
            respondent: specialist,
            panel: AuditPanel {
                members: vec![account(3), account(4)],
                threshold: 2,
                fallback: account(5),
            },
            windows: AuditWindows {
                response_ms: 1,
                first_ms: 2,
                repeat_ms: 3,
                fallback_ms: 4,
            },
            response: Some([14; 32]),
            phase: CasePhase::Response,
            deadline: Timestamp::from_timestamp_millis(100),
            first: RoundTally::default(),
            repeat: RoundTally::default(),
            fallback_report: None,
            settlement_offer: None,
        };
        Self {
            buyer,
            specialist,
            dispute,
            case,
            replacement: ReplacementState::default(),
        }
    }
    fn material(&self, kind: &str, digest: Digest, uploader: AccountAddress) -> Material {
        Material {
            kind: kind.into(),
            digest: hex::encode(digest),
            agreement: hex::encode(self.case.subject),
            case_id: Some(hex::encode(self.dispute.key.id)),
            uploader: format!("wallet:testnet:{uploader}"),
            bytes: 123,
            created_at: chrono::Utc::now(),
        }
    }
    fn role(&self, viewer: AccountAddress) -> Option<&'static str> {
        if viewer == self.buyer {
            return Some("buyer");
        }
        if viewer == self.specialist {
            return Some("specialist");
        }
        reviewers(&self.case, &self.replacement)
            .find_map(|(member, role)| (member == viewer).then_some(role))
    }
    fn visible(&self, viewer: AccountAddress, file: &Material) -> bool {
        self.role(viewer).is_some_and(|role| {
            file.visible(
                role,
                viewer,
                self.case.subject,
                Some(&self.dispute),
                Some(&self.case),
            )
        })
    }
}

#[test]
fn current_assignment_controls_fallback_and_replacement_access() {
    let mut files = CaseFiles::new();
    let panel = account(3);
    let fallback = files.case.panel.fallback;
    let substitute = account(6);
    let unrelated = account(7);
    let evidence = files.material("evidence", files.case.evidence, files.buyer);
    for phase in [
        CasePhase::Response,
        CasePhase::Panel(ReviewRound::First),
        CasePhase::Panel(ReviewRound::Repeat),
    ] {
        files.case.phase = phase;
        assert!(files.visible(panel, &evidence));
        assert!(!files.visible(fallback, &evidence));
        assert!(!files.visible(unrelated, &evidence));
    }
    files.case.phase = CasePhase::Fallback;
    assert!(files.visible(fallback, &evidence));
    let decided = CasePhase::Decided(auditor_interface::AuditVerdict {
        key: files.dispute.key,
        subject: files.case.subject,
        question: files.case.question,
        decision: auditor_interface::BinaryDecision::No,
        source: auditor_interface::VerdictSource::Fallback(fallback),
    });
    files.case.phase = decided;
    files.case.fallback_report = Some([19; 32]);
    assert!(files.visible(fallback, &evidence));
    files.case.fallback_report = None;
    files.case.phase = CasePhase::Unresolved;
    let terms = ReplacementTerms {
        auditor: AuditorRef {
            account: substitute,
            revision: 2,
        },
        fee: Amount::from_micro_ccd(10),
        window_ms: 123,
    };
    files.replacement.proposal = Some(ReplacementOffer {
        terms,
        proposer: files.buyer,
    });
    assert!(files.visible(fallback, &evidence));
    assert!(!files.visible(substitute, &evidence));
    files.replacement.active = Some(terms);
    files.replacement.proposal = None;
    assert!(!files.visible(fallback, &evidence));
    assert!(files.visible(substitute, &evidence));
    let old_report = files.material("report", [21; 32], fallback);
    assert!(!files.visible(fallback, &old_report));
    assert!(!files.visible(substitute, &old_report));
    files.case.phase = CasePhase::Settled([22; 32]);
    assert!(files.visible(substitute, &evidence));
    assert!(!files.visible(unrelated, &evidence));
}

#[test]
fn parties_see_booking_materials_and_assigned_reviewers_only_see_case_references_and_their_own_report(
) {
    let files = CaseFiles::new();
    let reviewer = account(3);
    for (kind, digest) in [
        ("clause", files.dispute.clause),
        ("delivery", files.dispute.delivery.unwrap()),
        ("evidence", files.case.evidence),
        ("response", files.case.response.unwrap()),
    ] {
        let mut file = files.material(kind, digest, files.buyer);
        if kind != "response" {
            file.case_id = None;
        }
        assert!(files.visible(reviewer, &file));
        file.digest = hex::encode([42; 32]);
        assert!(!files.visible(reviewer, &file));
    }
    for kind in ["change", "correction", "settlement"] {
        let file = files.material(kind, files.case.evidence, files.specialist);
        assert!(!files.visible(reviewer, &file));
        assert!(files.visible(files.buyer, &file));
        assert!(files.visible(files.specialist, &file));
    }
    let mut report = files.material("report", [16; 32], reviewer);
    assert!(files.visible(reviewer, &report));
    assert!(!files.visible(account(4), &report));
    assert!(files.visible(files.buyer, &report));
    report.case_id = Some(hex::encode([46; 32]));
    assert!(!files.visible(reviewer, &report));
    let mut response = files.material("response", files.case.response.unwrap(), files.specialist);
    response.case_id = None;
    assert!(!files.visible(reviewer, &response));
    let mut prior = files.material("evidence", files.case.evidence, files.buyer);
    prior.agreement = hex::encode([17; 32]);
    assert!(!files.visible(reviewer, &prior));
    assert!(files.visible(files.buyer, &prior));
}

#[test]
fn missing_or_disagreeing_chain_evidence_cannot_authorize_a_reviewer() {
    let mut files = CaseFiles::new();
    let reviewer = account(4);
    let agreement = files.case.subject;
    let file = files.material("evidence", files.case.evidence, files.buyer);
    assert!(!file.visible("panel", reviewer, agreement, None, Some(&files.case)));
    assert!(!file.visible("panel", reviewer, agreement, Some(&files.dispute), None));
    files.case.question = [99; 32];
    assert!(!file.visible(
        "panel",
        reviewer,
        agreement,
        Some(&files.dispute),
        Some(&files.case)
    ));
}
