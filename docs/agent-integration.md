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

A valid, permitted quote returns `quotePublished` and its shared `quoteRevision`. The backend copies the existing scope and acceptance criteria. Missing, revoked or expired permission returns a private `draft` with `quoteMandateRequired`. Terms outside the limits produce a private `draft` with `outsidePolicy`. A request for owner review produces an `ownerReview` receipt. The participant opens the proposal to read it. Agreement, funding and signing use their existing human approval flows.

On a timeout, retry the same key with the same payload to retrieve the original receipt. On a revision conflict, reload the context and reassess before issuing a new action and key. The receipt and any published quote commit in one transaction.

## Local verification

With the local-persona API running on a disposable database, run `python3 tests/backend/agent_negotiation.py http://127.0.0.1:8080`. The test creates negotiations for the sample accounts and exercises both sides, including concurrent submissions, revocation, expiry, limits and private receipts. The browser suite exercises the owner controls. This stage runs without a model provider. [Workspace verification](workspace.md#verification)
