# Marketplace agents

The client and specialist each have a private agent context. Research produces a recommendation for its owner. Publishing a question or numeric offer requires a separate grant. The owners approve the agreement and sign their wallet actions personally.

## Enable the worker

For a local demo, put `OPENAI_API_KEY` in the ignored root `.env`. For a production-mode deployment, use its `.env.production` overrides. `OPENAI_MODEL` selects the model and defaults to `gpt-6-luna`. The selected model must support the Responses API and strict JSON Schema output. Start the stack or use its managed update to apply a change. Only the ordinary worker receives the provider credentials. [Deployment commands](backend-operations.md#choose-a-deployment)

The workspace displays the model reported by the worker. Each request binds consent to that model. An owner can continue manually if the worker or provider is unavailable. A recent heartbeat indicates the configured model. A successful model request demonstrates provider access.

## Research and matching

| Task | What the agent can do | What the owner decides |
| --- | --- | --- |
| Draft a brief | Suggest scope, acceptance criteria, effort and relevant qualifications from a description. | Review and save the brief, budget and required policies. |
| Find candidates | Compare published offers against price, deadline, skills and issuer evidence. Explain alternatives, blockers and gaps. | Choose whom to invite or change the requirements. |
| Assess an invitation | Relate project references and work samples to the current revision. Give each party a private assessment of fit and outstanding questions. | Decide what to ask, share or accept. |
| Negotiate | Use a time-limited grant to ask a question, propose a price or counter an existing quote. Hand an unresolved decision to the owner. | Set private limits, resolve handoffs and approve the exact final quote. |

A work sample contains the contributor's description and date. Its owner can check a public GitHub repository, pull request or HTTPS page and preview the observation before attaching it. A repository can establish what language it reports. A pull request can establish a GitHub author's contribution. Linking that identity to a wallet or establishing who performed all of the work takes separate evidence. A checked webpage establishes what the page said at the time it was read. Wallet proof of the required qualification happens at booking.

The search evaluates the catalogue and passes up to eight checked candidates to the model. It reports partial coverage when the scan reaches its limit. A verified fit, an alternative date, a blocker and missing facts remain distinct in the result. The client can inspect the evidence for individual recommendations. Reports are bound to their inputs. Changes to terms, evidence, budget or material eligibility can require a new comparison.

## Dialogue and permissions

Under **Private agent settings and activity**, each owner sets a price range, maximum minutes and latest date. A separate expiring mandate grants permission for clarifications, numeric offers or both. Opting in allows up to three model turns for that owner. A shared message or quote can wake the other authorized agent. A custom question, an unknown fact or terms outside the grant can require an owner response. A handoff records the reason and proposed terms privately.

The worker checks the current revisions and permissions before publishing. A changed scope or acceptance criteria invalidates the grant. A queued turn with revoked authority cannot publish. Each owner can stop their agent. An agent-authored quote records neither owner's approval. Both owners approve the same revision before funding. Each wallet signature remains a separate decision.

The worker sends only the context for the selected task, using independent requests with `store: false`. Private delivery files and wallet proofs are excluded. A shared question or numeric offer becomes visible to the other party. The owner's limits, private drafts and reasons stay in their own workspace.

## HTTP interface

Use the authenticated workspace session, actor header and one idempotency key per write intent. Model requests must name the currently displayed `expectedModel`. Owner decisions refer to the exact proposal revision they reviewed. [Session and write conventions](../apps/backend/README.md#sessions-and-writes)

Brief drafting uses `GET` or `POST /api/agent/brief-draft`. Candidate analysis uses `GET` or `POST /api/briefs/{id}/matches/analysis`. The remaining paths below are relative to `/api/proposals/{id}/agent`.

| Operation | Purpose |
| --- | --- |
| `GET /context`, `GET /assessment` | Read the signed-in participant's permissions, shared evidence, outstanding questions and private assessment. |
| `GET /research`, `POST /research` | Read or request a private model comparison of this proposal. An outdated comparison requires a fresh request. An unavailable eligibility recheck can be retried. |
| `POST /clarifications`, `POST /clarifications/{questionId}/answer` | Ask about the current revision or answer with a note and optional supporting source. The respondent can mark a fact unknown. |
| `PUT /policy`, `PUT /mandate` | Set price, effort and date limits, then grant or revoke time-limited permissions. Carry the expected policy and mandate revisions where applicable. |
| `POST /model` | Enable bounded model turns for the current policy and mandate, or stop them. |
| `POST /intents`, `GET /intents`, `POST /jobs`, `GET /jobs` | Evaluate a structured action, queue it or inspect the owner's outcomes. |
| `POST /reviews/{reviewId}/resolve` | End a private review or resume it with a specified, revision-bound next action. |

## Rehearse the agent workflow

CI uses a local provider fixture for permissions, retries and handoffs. For an intentional paid provider check, use a disposable demo with the worker configured, then run the following command against that demo's address.

```sh
python3 tests/backend/model_rehearsal.py --url http://127.0.0.1:8080
```

Add `--negotiation-only` to exercise a quote, counteroffer and owner approvals on a fixed invitation. `--check-github` and `--check-webpage` enable the respective public source checks during discovery. For an offline replay of the work and payouts after agreement, see the [hiring rehearsal](hiring-rehearsal.md).
