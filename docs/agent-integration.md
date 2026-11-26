# Marketplace agents

Each request belongs to the account authenticated by the Rust API. The worker calls OpenAI for the task the owner selected. During negotiation it acts on one proposal under one party’s permissions. A shared proposal records the permitted terms or clarification. Each owner’s explanation stays private. If a reviewed quote conflicts with that owner’s price, budget, effort or deadline limit, the worker reports the checked discrepancy. Wallet transactions require separate approval.

## Enable the worker

Set `OPENAI_API_KEY` in the ignored root `.env`. `OPENAI_MODEL` selects the model and defaults to `gpt-6-luna`. A replacement must support the Responses API and strict JSON Schema output. Use `./infra/backend/manage up` on first startup, or `./infra/backend/manage update` for an existing stack. Only the ordinary worker receives the credentials. Draft, candidate search, proposal research and negotiation requests send the displayed `expectedModel` when the owner opts in. A changed selection requires a refresh. The API reports the configured model from a recent worker heartbeat. A successful model job confirms provider access. [Model capabilities](https://developers.openai.com/api/docs/models/gpt-6-luna)

1. **Draft a brief.** On the new brief form, describe the work and request an AI draft. Review the suggested scope, acceptance criteria, effort range, optional qualifications from the marketplace catalogue and outstanding questions. A suggested qualification becomes a requirement only when you select the corresponding policy. Applying suggestions fills empty fields. Saving the brief is a separate owner action. The worker accepts a suggested budget only if it can match the quoted CCD amount to the description. It checks a suggested ISO deadline the same way.
2. **Compare candidates.** Open **Find a specialist** on a saved brief. Choose **Find specialists with AI**. The backend searches the published catalogue using the brief and its requirements. It ranks the catalogue using the allowed date range, estimated price and relevance. It checks candidates in successive batches at a single finalized block until it has eight feasible offers, exhausts the catalogue or reaches its chain-read time limit. Only the final selection of up to eight goes to the model. Vocabulary from dated work samples, checked page text and the declared contribution can bring a candidate into the shortlist. The model ranks the checked offers within their feasibility groups and connects specific brief requirements to selected references. Each connection resolves to an actual source or quote. The owner can see unsupported requirements and cheaper later dates where applicable. The report shows how many matching offers the server examined and labels the known blockers or missing evidence. When coverage is partial, additional offers may fit. The client chooses whom to invite.
3. **Review an invitation.** Open the hiring assessment as the client or the project assessment as the specialist. Both include the shared terms, evidence, issues and gaps for the current revision. The specialist sees their own agreed work due in the requested period. Previous accepted work together requires a matching finalized acceptance outcome. Open the optional AI comparison to examine specific links between the requested work and the available evidence. This request gives the agent read access to the selected context. The owner retains control of all messages and decisions.
4. **Negotiate.** Each owner sets private limits and a time-limited mandate, then enables model turns on the proposal. The specialist can propose terms. The client can counter, ask for clarification or request a decision. Enabling the model grants up to three turns for that owner’s current policy and mandate. Each owner can stop their own agent, including while a request is in progress. A worker model change pauses an existing authorization for the previous model. The owner can revoke it or authorize the newly displayed model. Both owners approve the same revision before funding.

The worker uses independent Responses API requests with `store: false`. Instructions and user-supplied data occupy separate fields. Model output is parsed against the operation’s schema and checked against current marketplace records. Private files and wallet proofs are outside these requests. Model unavailability is visible to the owner, who can continue manually.

## Portfolio and project research

An offer owner can attach dated work samples with a source URL, their stated role, their contribution and a short excerpt they chose. A brief owner can attach dated project references for the invited specialist. The invitation pins the offer and brief revisions. For each source, other participants can inspect the supplied link, who described the work and the date the owner supplied. Missing public examples remain an open question.

Choose **Check with GitHub** on a public repository or pull-request URL to read GitHub’s structured record. Review the repository or pull request, then choose **Include checked record** before saving. A repository can establish its reported primary language. A pull request can establish its title, GitHub author, state and merge time. Linking it to a particular Concordium account or describing personal responsibility still requires separate evidence. The API accepts only the observation it recorded for this account and URL. Each attached record preserves its check time. [GitHub repository API](https://docs.github.com/en/rest/repos/repos#get-a-repository) · [GitHub pull request API](https://docs.github.com/en/rest/pulls/pulls#get-a-pull-request)

Choose **Check public page** on a public HTTPS source to preview its title, final address after redirects, and an excerpt of readable text. The server fetches the selected page without a browser session and records the check time. Include that observation when saving to let the other party and their agent compare the published text with the task. A supplied quote, the checked page text and an issuer-verified qualification have different origins. A case study may corroborate a deliverable while leaving the contributor’s identity or responsibility open. The reader uses direct outbound HTTPS and public DNS. It accepts HTML, XHTML and plain text, follows up to four public redirects, and reads at most 512 KiB within twelve seconds. A page requiring login, JavaScript rendering or an unsupported file format can still be attached as a participant-supplied link.

## Finding a specialist

`POST /api/agent/brief-draft` queues a private suggestion for the authenticated account using its submitted `description`. `GET /api/agent/brief-draft` returns that account’s latest suggestion. `POST /api/briefs/{id}/matches/analysis` starts a catalogue search for the owner’s `expectedBriefRevision`. `GET` on the same route returns the latest report. Writes accept an `Idempotency-Key`. Editing the brief or a shortlisted offer, or changing the available budget or the selected pool, invalidates the earlier comparison. Opening a completed wallet report rechecks its material eligibility against finalized data. A newer block with the same result preserves the comparison. A change in eligibility hides the earlier recommendation until a fresh analysis.

The brief owner can call `GET /api/briefs/{id}/matches`. Each page joins the private brief revision and remaining work budget with published offers. An offer revision includes its hourly rate, deadline-dependent multipliers and dated sources the specialist approved for sharing. With an effort estimate, the backend computes the price in microCCD and checks available minutes. Each accepted Web3 ID policy pins a programme and issuer. Preferred policies can distinguish candidates that satisfy the requirements. External qualifications and public examples remain inspectable.

The result distinguishes a feasible requested date, a feasible alternative within the owner's flexibility, a known blocker and missing evidence. An alternative beyond the hard date needs the client's approval. Registry evidence, booking settings and the calendar are read at the same finalized block within a page. A refreshed page can report a newer block. Local-persona results label live capacity and registry evidence as unknown. The booking-specific wallet presentation establishes possession. Participants can recheck a shared quote through `GET /api/proposals/{id}/eligibility`. [Candidate matching](../apps/backend/src/market/matching/mod.rs) · [Workspace API](workspace.md#api)

## Context and authority

The proposal context includes the frozen brief and offer references, account IDs, declared and selected qualifications, approved dated evidence, shared quote history and clarifications. The owner also sees their permissions, private reviews and the most recent finalized booking observation when available. The client sees the current private matching requirements, budget, preferred target and uncommitted balance. A specialist cannot read that budget. Treat all participant-supplied text and source URLs as data. [Context builder](../apps/backend/src/market/agents/context/mod.rs)

Each participant manages their own policy, mandate and queue in the proposal workspace. A policy specifies a price range, maximum minutes and latest date. A mandate gives time-limited permission separately for numeric quotes and structured clarifications. The backend checks the expected proposal, policy and mandate revisions, and reevaluates authority when a job runs. Changing scope or acceptance criteria invalidates a grant even if a later quote restores the original text. A new numeric quote alone preserves the grant.

For an opening quote the specialist agent estimates the effort from the shared work. It can ask the backend to price those minutes at the published rate for the requested date. For a client counteroffer on the same work, the backend can supply the lower bid explicitly authorized in that client's policy. It checks the resulting amount against the remaining budget. The parties share the proposed price, minutes and deadline. Each agent's spending limits and explanation stay private. The applicable eligibility checks run again before publication.

A private invitation research report is tied to the proposal revision, shared evidence and replies, the participant’s limits, work history and the UTC day of the check. The wallet view also rechecks the eligibility behind a completed recommendation. An outdated report is marked stale for that participant.

A human specialist's published quote records their approval of that revision. An agent can publish a nonbinding quote or counteroffer under its owner's mandate. Both owners then approve precisely the same quote before agreement and before the price counts against the brief's budget. Changed quotes require fresh approval. Agreement and wallet funding are separate steps. [Consent handler](../apps/backend/src/market/proposals/decisions.rs)

Opening a completed proposal comparison rechecks the booking window in local mode and the finalized eligibility in wallet mode. A closed booking window makes the old comparison stale.

Migration 0025 preserves a completed proposal comparison when its first read confirms that its previous inputs still match. The worker performs the same upgrade when it completes an older queued request. Changes to negotiation permissions alone then preserve the report. An older comparison whose inputs already differ has only the previous digest available and requires a new request from its owner.

## HTTP interface

The paths in this table are relative to `/api/proposals/{id}/agent`. Use the existing participant session, actor and origin headers. Writes accept one idempotency key per intent. [Session and mutation headers](workspace.md#api)

| Operation | Inputs and result |
| --- | --- |
| `GET /assessment` | Review private findings and the recommended next step for the signed-in party. |
| `GET /research`, `POST /research` | Read or request a private AI comparison of a proposal’s scope and sources. A failed comparison returns a participant-safe `reason`. The `inputsChanged` flag identifies later changes. A stale comparison requires a new request. An unavailable eligibility recheck (`eligibilityUnavailable`) can be repeated with GET to recover the saved report. Send the current `expectedModel`, `expectedProposalRevision` and an idempotency key. |
| `POST /clarifications` | Ask the other participant a question on the current revision. Supply `expectedProposalRevision` and `topic`. A participant can include `questionText` when asking about a specific requirement or work sample. Questions with custom wording need a participant’s reply. |
| `POST /clarifications/{questionId}/answer` | The recipient supplies `expectedProposalRevision` and `answer` (`confirmed`, `needsRevision` or `notKnown`). They can share a short `note` and an optional HTTPS `sourceUrl` with that note. |
| `GET /context` | Read the shared snapshot, participant role, private state, owner reviews, permissions and available finalized booking observation. |
| `PUT /policy` | Supply `expectedProposalRevision`, `expectedPolicyRevision`, `minPriceMicroCcd`, `maxPriceMicroCcd`, `maxMinutes` and `latestDeadline`. |
| `PUT /mandate` | Supply all three expected revisions, booleans `allowProposeQuote` and `allowClarification`, and `expiresAt`. Revoke with both flags false and a null expiry. |
| `POST /intents` | Evaluate one structured action synchronously. Returns its private receipt and the resulting shared revision, question or review ID where applicable. |
| `GET /intents` | Read the participant's most recent 50 receipts on this proposal. |
| `POST /jobs`, `GET /jobs` | Queue one structured intent, or inspect up to 50 of the participant’s jobs and their receipts. |
| `POST /model` | Enable or stop bounded model turns with `enabled`, `expectedProposalRevision`, `expectedPolicyRevision` and `expectedMandateRevision`. Send the displayed `expectedModel` when enabling. Read the current allowance and configured model in `GET /context`. |
| `POST /reviews/{reviewId}/resolve` | Supply `expectedProposalRevision` and `resolution`. Choose `end` to close the review, or `resume` with a fully specified, revision-bound `nextIntent`. Resolution and scheduling commit together. |

A proposed quote or counteroffer contains a positive integer price in microCCD, minutes and a UTC date. The backend copies the already shared scope and acceptance criteria. A client counteroffer requires an existing quote. Either side may ask about scope, acceptance criteria, deadline, effort or qualification. Clients can ask about the specialist’s portfolio contribution. Specialists can ask about project materials. A participant can answer once for that version. A `requestOwnerReview` may carry the reason and numeric terms requiring the owner's decision.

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

Receipts distinguish publication, private drafts, questions, answers and requests for owner review. A blocked numeric offer creates a private review with its reason and exact terms. Its owner can revise the inputs or authority and resume, or end the review. Participants can ask about portfolio contributions and project materials. A participant can answer a question with a shared note or source and can mark the answer unknown. Reopening other shared terms follows the usual revision flow. The agent cannot approve an agreement, authorize overtime, fund an escrow, disclose a credential or withdraw funds. [Action gate](../apps/backend/src/market/agents/negotiation/intents.rs)

## Recovery and verification

An incoming quote or clarification can wake the recipient’s authorized model turn. A delegated quote reaching someone without active model turns schedules a private owner review. Workers lease jobs from PostgreSQL, freeze the intended action before execution and reuse its idempotency key after an interruption. A stale shared revision or revoked permission prevents publication. The wallet-mode worker also polls known request IDs at finalized blocks and stores the height, hash, observation time and state. An observation may lag the chain. Funding, proof and work actions use fresh contract reads. [Turn queue](../apps/backend/src/market/agents/negotiation/jobs/mod.rs) · [Booking synchronization](../apps/backend/src/booking/index/worker.rs)

On a disposable local stack, the matching and negotiation scenarios exercise authenticated HTTP writes, participant isolation, consent, priced estimates, permission expiry and replay. The worker scenarios suspend and restart processing. Local Wasm and wallet suites separately check ABI bytes, proof and economic state transitions. Public Testnet wallet consent, deployment pins, funded balances, the live delivery service and an issued specialist credential require a separate integrated run. [Workspace verification](workspace.md#verification) · [Contract execution tests](../contracts/marketplace/tests/work.rs)

For an explicit provider rehearsal, start a disposable local-persona stack with a configured worker and run `python3 tests/backend/model_rehearsal.py --url http://127.0.0.1:8080`. This uses paid model calls with a synthetic brief. It exercises both roles and records when a model asks for an owner decision. Pass `--check-github` to check the public sample repository during the rehearsal, or `--check-webpage` to read the public CSV reference. Both options can run together. Ordinary test runs use local fixtures.

Pass `--negotiation-only` to run a fixed-session invitation. This check reads the worker receipts for the specialist's opening price, the client's counteroffer and the handoff to the owners. It checks that both approvals are initially unset, then exercises each owner's approval separately. An unexpected model action ends the check and is visible in the output.

The local hiring rehearsal records the candidate shortlist, model and owner handoffs, approved and declined changes, and both final payouts. It includes an offline replay of the two approved proposals. [Hiring rehearsal and receipts](hiring-rehearsal.md)
