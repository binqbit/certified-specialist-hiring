# Marketplace API

The browser uses the same origin for the workspace and `/api`. The API stores private offers, briefs, proposals and wallet attempt records. The worker handles agent jobs and reconciles known bookings with finalized chain state. A separately credentialed delivery signer issues private access receipts. [Architecture](../../docs/architecture.md) · [Deployment and recovery](../../docs/backend-operations.md)

## Sessions and writes

Read `/api/session` for the current actor. In demo mode, `POST /api/session/local` selects a synthetic account. In wallet mode, `/api/session/challenge` and `/api/session/verify` prove control of a Testnet account for the configured origin. The browser receives an HTTP-only session cookie. Sign out with `DELETE /api/session`.

Send `X-CSH-Request: 1` on mutations. Authenticated product writes and sign-out also carry `X-CSH-Actor` for the acting session. For idempotent offer, brief, negotiation and proposal writes, generate one `Idempotency-Key` per intent. A retry uses the same key, payload and reviewed revision. Read the resource again before acting on a revision conflict.

## Resource groups

Paths below are relative to `/api`.

| Resource | Purpose |
| --- | --- |
| `/accounts/{address}`, `/offers`, `/offers/mine`, `/profile/avatar` | Read public wallet profiles and published services. Owners manage their own offers and account photo. |
| `/qualifications/recommendations`, `/chain/specialists/{account}/qualifications` | Read the advisory catalogue and a specialist's finalized portfolio. |
| `/evidence/github`, `/evidence/webpage` | Preview a public source. Its owner chooses which checked observations to share. |
| `/briefs`, `/briefs/{id}/matches`, `/briefs/{id}/matches/analysis` | Manage a private brief, page through eligibility results or request a private comparison. Pass the returned cursor as `after` for the next results. |
| `/proposals`, `/proposals/{id}/quote`, `/proposals/{id}/decision`, `/proposals/{id}/eligibility` | Share a frozen snapshot, review quote revisions, accept or decline, and check the current terms. |
| `/agent/brief-draft`, `/proposals/{id}/agent/…` | Request a private draft, inspect evidence, manage permissions and exchange authorized clarifications and offers. [Agent HTTP interface](../../docs/agent-integration.md#http-interface) |
| `/registry/account`, `/registry/lists`, `/registry/lists/inspect`, `/specialist/setup` | Read published terms and lists or prepare the signed-in specialist's own offer and capacity updates. |
| `/chain`, `/chain/challenges`, `/chain/presentations` | Read deployment information and use the Web3 ID verifier through the workspace origin. |
| `/proposals/{id}/booking`, `/proposals/{id}/booking/prepare`, `/proposals/{id}/booking/finalized` | Read live booking state, prepare a funding review or inspect the worker's last finalized observation. |
| `/proposals/{id}/work`, `/work/assignments` | Read work state and available actions, or locate cases assigned to the current wallet account. |

## Wallet recovery and private materials

Before a booking or work transaction opens Wallet, `POST /proposals/{id}/wallet-attempts` records the reviewed action with a fresh UUID. Read recent attempts with `GET` on the same path. `POST /proposals/{id}/wallet-attempts/{attempt}` accepts `attach` for a returned hash, `recover` for a hash found later in Wallet or `cancel` for an unsubmitted action. Reconciliation checks the sender, deployment, method, amount and encoded parameters against the finalized transaction. A recorded attempt cannot spend funds. New paid booking attempts require the delivery-and-payout lifecycle. Existing transaction hashes can still be reconciled, and pending refunds use the finalized request ID.

Upload private bytes with `PUT /proposals/{id}/work/materials/{agreement}/{kind}/{digest}`. Download an authorized attachment with `GET /proposals/{id}/work/materials/{digest}`. The SHA-256 digest must match the contents and the limit is 16 MiB per file. Access depends on the current booking and role. The delivery signer checks the submitted version independently before issuing its access receipt.
