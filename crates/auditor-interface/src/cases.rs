//! Contract-neutral audit questions, signed-by-transaction reports and final decisions.
use concordium_std::*;

#[derive(Serialize, SchemaType, Clone, Copy, Debug, PartialEq, Eq)]
pub struct CaseKey {
    /// The contract which opened this case. The audit contract derives it from the call.
    pub consumer: ContractAddress,
    pub id: [u8; 32],
}

#[derive(Serialize, SchemaType, Clone, Copy, Debug, PartialEq, Eq)]
pub struct AuditWindows {
    pub response_ms: u64,
    pub first_ms: u64,
    pub repeat_ms: u64,
    pub fallback_ms: u64,
}

impl AuditWindows {
    /// Latest end of fallback review if every preceding phase takes its full window.
    pub fn deadline_from(self, start: Timestamp) -> Option<Timestamp> {
        let mut deadline = start;
        for span in [
            self.response_ms,
            self.first_ms,
            self.repeat_ms,
            self.fallback_ms,
        ] {
            if span == 0 {
                return None;
            }
            deadline = deadline.checked_add(Duration::from_millis(span))?;
        }
        Some(deadline)
    }
}

#[derive(Serialize, SchemaType, Clone, Debug, PartialEq, Eq)]
pub struct AuditPanel {
    #[concordium(size_length = 1)]
    pub members: Vec<AccountAddress>,
    pub threshold: u8,
    pub fallback: AccountAddress,
}

#[derive(Serialize, SchemaType, Clone, Debug, PartialEq, Eq)]
pub struct OpenCase {
    pub id: [u8; 32],
    /// Immutable version of the consumer's record.
    pub subject: [u8; 32],
    /// Commitment to the exact binary question, including any disputed clause.
    pub question: [u8; 32],
    /// Commitment to the claimant's evidence package.
    pub evidence: [u8; 32],
    pub claimant: AccountAddress,
    pub respondent: AccountAddress,
    pub panel: AuditPanel,
    pub windows: AuditWindows,
}

#[derive(Serialize, SchemaType, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewRound {
    First,
    Repeat,
}

#[derive(Serialize, SchemaType, Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuditAnswer {
    Yes,
    No,
    Insufficient,
}

#[derive(Serialize, SchemaType, Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinaryDecision {
    Yes,
    No,
}

#[derive(Serialize, SchemaType, Clone, Copy, Debug, PartialEq, Eq)]
pub struct CaseCommitment {
    pub key: CaseKey,
    pub digest: [u8; 32],
}

#[derive(Serialize, SchemaType, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SubmitReview {
    pub key: CaseKey,
    pub round: ReviewRound,
    pub answer: AuditAnswer,
    /// Hash of this reviewer's private report.
    pub report: [u8; 32],
}

#[derive(Serialize, SchemaType, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SubmitFallback {
    pub key: CaseKey,
    pub decision: BinaryDecision,
    pub report: [u8; 32],
}

#[derive(Serialize, SchemaType, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReviewKey {
    pub key: CaseKey,
    pub round: ReviewRound,
    pub auditor: AccountAddress,
}

#[derive(Serialize, SchemaType, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReviewRecord {
    pub answer: AuditAnswer,
    pub report: [u8; 32],
}

#[derive(Serialize, SchemaType, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RoundTally {
    pub yes: u8,
    pub no: u8,
    pub insufficient: u8,
}

#[derive(Serialize, SchemaType, Clone, Copy, Debug, PartialEq, Eq)]
pub enum VerdictSource {
    Panel(ReviewRound),
    Fallback(AccountAddress),
}

#[derive(Serialize, SchemaType, Clone, Copy, Debug, PartialEq, Eq)]
pub struct AuditVerdict {
    pub key: CaseKey,
    pub subject: [u8; 32],
    pub question: [u8; 32],
    pub decision: BinaryDecision,
    pub source: VerdictSource,
}

#[derive(Serialize, SchemaType, Clone, Copy, Debug, PartialEq, Eq)]
pub enum CasePhase {
    Response,
    Panel(ReviewRound),
    Fallback,
    Decided(AuditVerdict),
    Settled([u8; 32]),
    Unresolved,
}

#[derive(Serialize, SchemaType, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SettlementOffer {
    pub proposer: AccountAddress,
    pub digest: [u8; 32],
}

#[derive(Serialize, SchemaType, Clone, Debug, PartialEq, Eq)]
pub struct AuditCase {
    pub subject: [u8; 32],
    pub question: [u8; 32],
    pub evidence: [u8; 32],
    pub claimant: AccountAddress,
    pub respondent: AccountAddress,
    pub panel: AuditPanel,
    pub windows: AuditWindows,
    pub response: Option<[u8; 32]>,
    pub phase: CasePhase,
    /// Exclusive end of the active response, panel or fallback window.
    pub deadline: Timestamp,
    pub first: RoundTally,
    pub repeat: RoundTally,
    pub fallback_report: Option<[u8; 32]>,
    pub settlement_offer: Option<SettlementOffer>,
}

/// A consumer can register one exact, agreed condition for closing this case
/// before a verdict. Ordinary cases have no such consumer authority.
#[derive(Serialize, SchemaType, Clone, Debug)]
pub struct GovernedCase {
    pub case: OpenCase,
    pub resolution: Option<[u8; 32]>,
}

#[derive(Serialize, SchemaType, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReviewerActivity {
    pub account: AccountAddress,
    pub first: bool,
    pub repeat: bool,
}

#[derive(Serialize, SchemaType, Clone, Debug, PartialEq, Eq)]
pub struct CaseActivity {
    #[concordium(size_length = 1)]
    pub members: Vec<ReviewerActivity>,
    pub fallback: bool,
    pub paid_replacement: Option<ReplacementTerms>,
}

#[derive(Serialize, SchemaType, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReplacementTerms {
    pub auditor: crate::AuditorRef,
    pub fee: Amount,
    pub window_ms: u64,
}
#[derive(Serialize, SchemaType, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReplacementConsent {
    pub key: CaseKey,
    pub expected_revision: u32,
    pub terms: ReplacementTerms,
}
#[derive(Serialize, SchemaType, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReplacementRef {
    pub key: CaseKey,
    pub expected_revision: u32,
}
#[derive(Serialize, SchemaType, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReplacementOffer {
    pub proposer: AccountAddress,
    pub terms: ReplacementTerms,
}
#[derive(Serialize, SchemaType, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct ReplacementState {
    pub revision: u32,
    pub proposal: Option<ReplacementOffer>,
    pub active: Option<ReplacementTerms>,
}
/// Phase-local evidence supplied by the audit contract during a read-only
/// call to the originating consumer. Each party approves the quoted fee.
#[derive(Serialize, SchemaType, Clone, Debug, PartialEq, Eq)]
pub struct ReplacementLimitQuery {
    pub key: CaseKey,
    pub activity: CaseActivity,
}

#[derive(Serialize, SchemaType, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConsumerSettlement {
    pub commitment: CaseCommitment,
    pub party: AccountAddress,
}
