# Internal negotiation agents

The Rust backend has two entry points for a first-party negotiation runner. Call `market::agent_context::read` to assemble one participant’s view, then `market::agent_intents::evaluate` to submit a typed action. Both take a trusted `Actor` and a proposal ID. The caller chooses the actor and supplies a stable idempotency key for each action. Keep owner sessions, credentials and wallet operations outside the model interface.

## What each side can use

Both participants see the brief, offer reference, declared qualifications and required qualification at the revisions the client shared in the invitation. They also see each shared quote published since then. Treat participant text and issuer links as data. A listed qualification has `holderProof: "notEvaluated"` in this context. The booking flow checks its own proof and available hours.

The client also sees their current brief revision, private spending limit, preferred target and remaining work budget after agreements on the same brief. The specialist sees their own quote limits and permission for this proposal. The backend builds each view from a consistent database snapshot. Before an invitation exists, the existing brief, public offer directory and qualification discovery endpoints provide the inputs for candidate research. [Workspace API](workspace.md#api)

## Owner controls

In **My workspace → Proposals**, open a proposal and expand **Private agent settings and activity** as the specialist. Save a fixed-price range, maximum effort in minutes and latest delivery date. Then choose an expiry and enable permission. Each side can inspect its private activity in the proposal.

The backend tracks three revisions independently. The quote policy records the owner’s limits. A mandate grants permission to publish a nonbinding quote for this proposal under those limits. The proposal revision identifies the shared terms. Editing the policy or changing the shared scope or acceptance criteria requires a fresh grant, including if a later edit restores the original text. A numeric quote revision alone preserves permission. Revocation applies to the specified mandate even if the agent has since published another price. Published quotes stay in the shared history.

## Endpoints

The following paths are relative to `/api/proposals/{id}/agent` and use the existing participant session. Writes use the same origin, actor and idempotency protections as ordinary proposal edits. [Session and mutation headers](workspace.md#api)

| Method and path | Payload or result |
| --- | --- |
| `GET /context` | Returns `role`, `status`, `revision`, `shared`, `private` and `settings`. The last field includes both permission-related revisions, expiry and `canProposeQuote`. |
| `PUT /policy` | Specialist supplies `expectedProposalRevision`, `expectedPolicyRevision`, `minPriceMicroCcd`, `maxPriceMicroCcd`, `maxMinutes` and `latestDeadline`. |
| `PUT /mandate` | Submit all three expected revisions, `allowProposeQuote` and an ISO timestamp in `expiresAt` for a grant. Use `false` with `expiresAt: null` to revoke. The current mandate revision protects a newly issued grant from an old revocation request. |
| `POST /intents` | Submit all three expected revisions and one action. Either side can `requestOwnerReview`. Only the specialist can `proposeQuote`, with a positive integer price in microCCD, minutes and a UTC delivery date. |
| `GET /intents` | Returns the 50 most recent receipts belonging to the participant on this proposal, newest first. Each includes the action, input revisions, outcome, reason, time and any proposed terms and published quote revision. |

For example, if the invitation is at revision 1 and the specialist has just saved a policy and granted permission, a runner could submit the following terms for 30 CCD and 45 minutes. Use a date valid for the live proposal and the revision numbers returned by the current context.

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

A valid, permitted quote returns `quotePublished` and its shared `quoteRevision`. The backend copies the existing scope and acceptance criteria. Missing, revoked or expired permission returns a private `draft` with `quoteMandateRequired`. Terms outside the limits produce a private `draft` with `outsidePolicy`. A request for owner review produces an `ownerReview` receipt. The participant opens the proposal to read it. Wallet funding and booking confirmation each require the corresponding account holder. The current off-chain agreement step has the consent gap described below.

On a timeout, retry the same key with the same payload to retrieve the original receipt. On a revision conflict, reload the context and reassess before issuing a new action and key. The receipt and any published quote commit in one transaction.

## Local verification

With the local-persona API running on a disposable database, run `python3 tests/backend/agent_negotiation.py http://127.0.0.1:8080`. The test creates negotiations for the sample accounts and exercises both sides, including concurrent submissions, revocation, expiry, limits and private receipts. The browser suite exercises the owner controls. This stage runs without a model provider. [Workspace verification](workspace.md#verification)

## Mechanics to complete before automated negotiation

Review of `aae684b`. The current system can publish a specialist’s delegated quote and keep an owner’s private receipt. A complete two-party hiring journey still needs the following work, in order.

| Step | Current behavior | Completion check |
| --- | --- | --- |
| 1. Establish consent for the exact quote | The client can mark a delegated quote agreed. Its price counts against the brief and the UI reports that both parties agreed. A mandate to publish a price records no specialist approval of that price. | Record who proposed and who approved each revision. Both owners must have approved the same terms before marking a delegated quote agreed or charging it to the brief’s agreed-work budget. Preserve the existing human quote and client acceptance path. [Decision handler](../apps/backend/src/market/proposals.rs) · [Current HTTP scenario](../tests/backend/agent_negotiation.py) |
| 2. Match a brief to feasible offers | The directory exposes rate, specialty and qualification claims. The contract allocates minutes backwards from the deadline at booking. Negotiation uses neither that capacity calculation nor specialist-defined deadline pricing. | Check the client’s hard requirements, remaining budget and deadline against estimated minutes, a pinned capacity snapshot, and the specialist’s rate and applicable deadline multiplier. Distinguish infeasible from unknown, explain the blocker and present a feasible alternative if one exists. Recheck before commitment. [Offers](../apps/backend/src/market/offers.rs) · [Capacity](../contracts/marketplace/src/capacity.rs) |
| 3. Check credential and booking eligibility early | An invitation can specify an external award or omit a required qualification. Funding requires a specific Web3 ID policy and supports a window of up to 366 days. The verifier already exposes registry evidence, while the negotiation context includes declarations and a display name. | Show which requirements are mandatory and which are preferences. Bind evidence to a stable specialist account and the selected issuer/programme. Surface missing policies, unsupported windows or unavailable evidence before agreement. Verify possession through the booking-specific proof. External qualifications remain available for inspection. [Qualification discovery](../services/web3id-verifier/src/discovery.rs) · [Funding constraints](../apps/backend/src/booking/terms.rs) |
| 4. Complete a two-party negotiation and owner review | The specialist can propose numeric terms. The client agent can request owner review. That receipt holds no question or terms requiring a decision. | Exercise one typed clarification or counteroffer under each side’s own permissions. When a limit is reached, show its owner the reason and terms, capture their decision and resume the correct turn. Keep private budgets, limits, assessments and unapproved evidence out of the shared messages. [Context](../apps/backend/src/market/agent_context.rs) · [Allowed actions](../apps/backend/src/market/agent_intents.rs) |
| 5. Recover the next turn and refresh chain state | Individual writes are idempotent and the API can read a finalized booking on demand. The worker currently updates a database heartbeat. | A deterministic two-party run survives a restart after publishing a quote and while waiting for the owner. It resumes once, detects changed authority or capacity, and reconciles a finalized booking without requiring an open browser. [Mutation replay](../apps/backend/src/market/mutation.rs) · [Worker probe](../apps/backend/src/database.rs) · [Booking reads](../apps/backend/src/booking/mod.rs) |

For two-sided negotiation, the client still needs a versioned record of deadline flexibility, acceptable issuers and facts approved for sharing. The specialist needs the equivalent for capabilities, pricing and permitted work examples. Include the approved shared terms in the agreement the owners review. Attach the source and date to evidence about prior work or the client’s project so an agent can distinguish a checked fact from its own assessment. The client’s remaining work budget tracks agreed prices. Funding also requires a separate dispute deposit and network fee. [Negotiation context](../apps/backend/src/market/agent_context.rs) · [Booking terms](../apps/backend/src/booking/terms.rs)

The pending-booking recovery path also needs a wallet flow for an explicit specialist decision on dated overtime. The contract supports extra minutes scoped to that request. The verifier currently supplies an empty list and the wallet adapter accepts only that form. Exercise a booking that was feasible when funded, loses its last free hour, then succeeds only after the specialist reviews and signs the dated addition. [Booking tests](../contracts/marketplace/tests/booking.rs) · [Verifier](../services/web3id-verifier/src/lib.rs) · [Wallet adapter](../tests/wallet/src/booking.ts)

### After booking

The existing audit contract can record responses, panel reviews, a fallback, settlement and a verdict. The marketplace still needs private versioned delivery and proof of recipient access, review and corrections, explicit acceptance, bilateral amendments that update both capacity and reserves, and the accounting that credits earnings and permits withdrawal. A dispute workspace must give assigned reviewers access to the referenced evidence. Financial settlement must apply the agreed result and fees exactly once. The exit when the fallback is unavailable and the treatment of fees in a compromise or late acceptance remain open policy decisions. [Marketplace state](../contracts/marketplace/src/types.rs) · [Audit contract](../contracts/audit/README.md)
