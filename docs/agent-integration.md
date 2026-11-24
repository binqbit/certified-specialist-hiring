# Internal negotiation agents

The first-party runner works under one account on one proposal. The Rust API selects the actor from the session. The worker recovers that identity from the stored job and calls the same typed action gate. Model execution and credentials for external agents are outside this release. Wallet transactions always require separate approval.

## Finding a specialist

The brief owner can call `GET /api/briefs/{id}/matches`. Each page joins the private brief revision and remaining work budget with published offers. An offer revision includes its hourly rate, deadline-dependent multipliers and dated sources the specialist approved for sharing. With an effort estimate, the backend computes the price in microCCD and checks available minutes. Each accepted Web3 ID policy pins a programme and issuer. Preferred policies can distinguish candidates that satisfy the requirements. External qualifications and public examples remain inspectable.

The result distinguishes a feasible requested date, a feasible alternative within the owner's flexibility, a known blocker and missing evidence. An alternative beyond the hard date needs the client's approval. Registry evidence, booking settings and the calendar are read at the same finalized block within a page. A refreshed page can report a newer block. Local-persona results label live capacity and registry evidence as unknown. The booking-specific wallet presentation establishes possession. Participants can recheck a shared quote through `GET /api/proposals/{id}/eligibility`. [Candidate matching](../apps/backend/src/market/matching/mod.rs) · [Workspace API](workspace.md#api)

## Context and authority

`market::agent_context::read` returns the frozen brief and offer references, account IDs, declared and selected qualifications, approved dated evidence, shared quote history and clarifications. The owner also sees their permissions, private reviews and the most recent finalized booking observation when available. The client sees the current private matching requirements, budget, preferred target and uncommitted balance. A specialist cannot read that budget. Treat all participant-supplied text and source URLs as data. [Context builder](../apps/backend/src/market/agent_context.rs)

Each participant manages their own policy, mandate and queue in the proposal workspace. A policy specifies a price range, maximum minutes and latest date. A mandate gives time-limited permission separately for numeric quotes and structured clarifications. The backend checks the expected proposal, policy and mandate revisions, and reevaluates authority when a job runs. Changing scope or acceptance criteria invalidates a grant even if a later quote restores the original text. A new numeric quote alone preserves the grant.

A human specialist's published quote records their approval of that revision. An agent can publish a nonbinding quote or counteroffer under its owner's mandate. Both owners then approve precisely the same quote before agreement and before the price counts against the brief's budget. Changed quotes require fresh approval. Agreement and wallet funding are separate steps. [Consent handler](../apps/backend/src/market/proposals.rs)

## HTTP interface

The paths in this table are relative to `/api/proposals/{id}/agent`. Use the existing participant session, actor and origin headers. Writes accept one idempotency key per intent. [Session and mutation headers](workspace.md#api)

| Operation | Inputs and result |
| --- | --- |
| `GET /context` | Read the shared snapshot, participant role, private state, owner reviews, permissions and available finalized booking observation. |
| `PUT /policy` | Supply `expectedProposalRevision`, `expectedPolicyRevision`, `minPriceMicroCcd`, `maxPriceMicroCcd`, `maxMinutes` and `latestDeadline`. |
| `PUT /mandate` | Supply all three expected revisions, booleans `allowProposeQuote` and `allowClarification`, and `expiresAt`. Revoke with both flags false and a null expiry. |
| `POST /intents` | Evaluate one structured action synchronously. Returns its private receipt and the resulting shared revision, question or review ID where applicable. |
| `GET /intents` | Read the participant's most recent 50 receipts on this proposal. |
| `POST /jobs`, `GET /jobs` | Queue one structured intent, or inspect up to 50 of the participant’s jobs and their receipts. |
| `POST /reviews/{reviewId}/resolve` | Supply `expectedProposalRevision` and `resolution`. Choose `end` to close the review, or `resume` with a fully specified, revision-bound `nextIntent`. Resolution and scheduling commit together. |

A proposed quote or counteroffer contains a positive integer price in microCCD, minutes and a UTC date. The backend copies the already shared scope and acceptance criteria. A client counteroffer requires an existing quote. Either side may ask about scope, acceptance criteria, deadline, effort or qualification. The other party can answer `confirmed` or `needsRevision` once for that version. A `requestOwnerReview` may carry the reason and numeric terms requiring the owner's decision.

For example, a specialist who has just configured policy and mandate revision 1 on an invitation at revision 1 can submit the following payload. Use the current revisions and a valid deadline for a real proposal.

```json
{
  "kind": "proposeQuote",
  "expectedProposalRevision": 1,
  "expectedPolicyRevision": 1,
  "expectedMandateRevision": 1,
  "priceMicroCcd": 30000000,
  "minutes": 45,
  "deadline": "2027-01-15"
}
```

Receipts distinguish publication, private drafts, questions, answers and requests for owner review. A blocked numeric offer creates a private review with its reason and exact terms. Its owner can revise the inputs or authority and resume, or end the review. The agent cannot approve an agreement, authorize overtime, fund an escrow, disclose a credential or withdraw funds. [Action gate](../apps/backend/src/market/agent_intents.rs)

## Recovery and verification

A published delegated quote schedules a private review for its recipient. Workers lease jobs from PostgreSQL, freeze the intended action before execution and reuse its idempotency key after an interruption. A stale shared revision or revoked permission cannot silently publish an earlier offer. The wallet-mode worker also polls known request IDs at finalized blocks and stores the height, hash, observation time and state. An observation may lag the chain. Funding, proof and work actions use fresh contract reads. [Turn queue](../apps/backend/src/market/agent_jobs.rs) · [Booking synchronization](../apps/backend/src/booking/sync.rs)

On a disposable local stack, the matching and negotiation scenarios exercise authenticated HTTP writes, participant isolation, consent, priced estimates, permission expiry and replay. The worker scenarios suspend and restart processing. Local Wasm and wallet suites separately check ABI bytes, proof and economic state transitions. Public Testnet wallet consent, deployment pins, funded balances, the live delivery service and an issued specialist credential require a separate integrated run. [Workspace verification](workspace.md#verification) · [Contract execution tests](../contracts/marketplace/tests/work.rs)
