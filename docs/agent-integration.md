# Internal negotiation agents

Each request belongs to the account authenticated by the Rust API. The worker calls OpenAI for the task the owner selected. During negotiation it acts on one proposal under one party’s permissions. A shared proposal records the permitted terms or clarification. Each owner’s explanation stays private. If a reviewed quote conflicts with that owner’s price, budget, effort or deadline limit, the worker reports the checked discrepancy. Wallet transactions require separate approval.

## Enable the worker

Set `OPENAI_API_KEY` in the ignored root `.env`. `OPENAI_MODEL` selects the model and defaults to `gpt-6-luna`. A replacement must support the Responses API and strict JSON Schema output. Use `./infra/backend/manage up` on first startup, or `./infra/backend/manage update` for an existing stack. Only the ordinary worker receives the credentials. Draft, candidate search and negotiation requests send the displayed `expectedModel` when the owner opts in. A changed selection requires a refresh. The API reports the configured model from a recent worker heartbeat. A successful model job confirms provider access. [Model capabilities](https://developers.openai.com/api/docs/models/gpt-6-luna)

1. **Draft a brief.** On the new brief form, describe the work and request an AI draft. Review the suggested scope, acceptance criteria, effort and questions. Applying suggestions fills empty fields. Saving the brief is a separate owner action. The worker accepts a suggested budget only if it can match the quoted CCD amount to the description. It checks a suggested ISO deadline the same way.
2. **Compare candidates.** Open **Find a specialist** on a saved brief. Choose **Find specialists with AI**. The backend searches the published catalogue using the brief and its requirements. It checks the eight most relevant matching offers, or all matches when fewer qualify. The model ranks the checked offers and selects supporting excerpts. The report shows the size of the matching pool, the number assessed and the known blockers or missing evidence. The client chooses whom to invite.
3. **Negotiate.** Each owner sets private limits and a time-limited mandate, then enables model turns on the proposal. The specialist can propose terms. The client can counter, ask for clarification or request a decision. Enabling the model grants up to three turns for that owner’s current policy and mandate. Each owner can stop their own agent, including while a request is in progress. A worker model change pauses an existing authorization for the previous model. The owner can revoke it or authorize the newly displayed model. Both owners approve the same revision before funding.

The worker uses independent Responses API requests with `store: false`. Instructions and user-supplied data occupy separate fields. Model output is parsed against the operation’s schema and checked against current marketplace records. Private files and wallet proofs are outside these requests. Model unavailability is visible to the owner, who can continue manually.

## Finding a specialist

`POST /api/agent/brief-draft` queues a private suggestion for the authenticated account using its submitted `description`. `GET /api/agent/brief-draft` returns that account’s latest suggestion. `POST /api/briefs/{id}/matches/analysis` starts a catalogue search for the owner’s `expectedBriefRevision`. `GET` on the same route returns the latest report. Writes accept an `Idempotency-Key`. Editing the brief or a shortlisted offer, and changes to the available budget or matching pool that affect the search snapshot, can make a report stale.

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
| `POST /model` | Enable or stop bounded model turns with `enabled`, `expectedProposalRevision`, `expectedPolicyRevision` and `expectedMandateRevision`. Send the displayed `expectedModel` when enabling. Read the current allowance and configured model in `GET /context`. |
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

An incoming quote or clarification can wake the recipient’s authorized model turn. A delegated quote reaching someone without active model turns schedules a private owner review. Workers lease jobs from PostgreSQL, freeze the intended action before execution and reuse its idempotency key after an interruption. A stale shared revision or revoked permission prevents publication. The wallet-mode worker also polls known request IDs at finalized blocks and stores the height, hash, observation time and state. An observation may lag the chain. Funding, proof and work actions use fresh contract reads. [Turn queue](../apps/backend/src/market/agent_jobs.rs) · [Booking synchronization](../apps/backend/src/booking/sync.rs)

On a disposable local stack, the matching and negotiation scenarios exercise authenticated HTTP writes, participant isolation, consent, priced estimates, permission expiry and replay. The worker scenarios suspend and restart processing. Local Wasm and wallet suites separately check ABI bytes, proof and economic state transitions. Public Testnet wallet consent, deployment pins, funded balances, the live delivery service and an issued specialist credential require a separate integrated run. [Workspace verification](workspace.md#verification) · [Contract execution tests](../contracts/marketplace/tests/work.rs)

For an explicit provider rehearsal, start a disposable local-persona stack with a configured worker and run `python3 tests/backend/model_rehearsal.py --url http://127.0.0.1:8080`. This uses paid model calls with a synthetic brief. It exercises both roles and records when a model asks for an owner decision. Ordinary test runs use a loopback Responses fixture.
