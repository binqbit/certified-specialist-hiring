# Architecture

A hiring agreement crosses three authority boundaries. PostgreSQL records the private brief and which proposal revision both participants approved. The client funds the request. The specialist’s wallet proves the requested qualification and signs confirmation. The marketplace contract records the funds and capacity for the accepted terms. A separate audit contract decides a disputed case.

## Repository map

| Responsibility | Implementation and ownership |
| --- | --- |
| Booking and escrow | [Marketplace contract](../contracts/marketplace/src). Booking and capacity are on-chain. `qualifications/` owns published policies, profiles and credential checks. `work/` owns delivery commitments, amendments, settlement accounting and withdrawals. `audit/` sends typed calls to the pinned audit contract. |
| Audit proceedings | [Audit contract](../contracts/audit/src) owns auditor registration, priced lists, panel selection, case rounds, replacements and verdicts. Its deployed Concordium contract name is `auditor_registry`. Both contracts share the [audit interface](../crates/auditor-interface/src) for request and result types. |
| Finalized Concordium reads | [Marketplace chain library](../crates/marketplace-chain/src) pins the network and contract module, reads bookings and checks issuer records at the selected finalized block. The same library supplies the [advisory catalogue](../crates/marketplace-chain/catalog) to the API and verifier. |
| Credential proof and signing | [Web3 ID verifier](../services/web3id-verifier/src) issues single-use challenges, verifies wallet presentations, checks the holder and signs a short-lived authorization for one booking. |
| Marketplace API and persistence | [Backend service](../apps/backend/src/service) wires HTTP routes, identity, readiness and metrics. [Market](../apps/backend/src/market) owns offers, briefs, shared proposals and approvals. `matching/` evaluates feasibility. `evidence/` retrieves and pins approved public sources to a revision. [SQL migrations](../apps/backend/migrations) define storage, constraints and role grants. |
| Internal agents | [Agent workflows](../apps/backend/src/market/agents) own brief drafting, candidate analysis, role-specific proposal research and delegated negotiation. They use the market’s eligibility and mutation rules. `provider/` handles the model API. The worker runs the queues and receives the OpenAI key. |
| Wallet transaction recovery | [Wallet attempts](../apps/backend/src/booking/attempts) records the participant’s intent before the wallet prompt. The worker compares a finalized signed call with its sender, deployment, parameters and amount, records the result and schedules a fresh booking observation. |
| Booking index | [Finalized booking index](../apps/backend/src/booking/index) reconciles known workspace request IDs for the pinned deployment. It stores the observed height, hash, time and work state. The projection supports history and locating assigned cases. Booking actions and access to private materials read current finalized state. |
| Delivery and private materials | [Booking and work](../apps/backend/src/booking) prepare wallet actions and authorize access to work and case files. The API uses private object storage. The independently credentialed delivery signer checks the recipient, committed key, version and content before issuing an access receipt. |
| Web workspace and wallet | [React workspace](../apps/web/src) groups screens by marketplace, accounts, qualifications, evidence, agents, booking and work. [Booking wallet](../packages/booking-wallet) provides shared transaction adapters and the standalone verifier page. The wallet checks the network, signer and decoded parameters before asking the holder to sign. |

## Runtime and trust boundaries

```mermaid
flowchart LR
    Browser[React workspace] --> API[Rust API]
    API --> DB[(PostgreSQL)]
    Worker[Agent queues] <--> DB
    Worker --> Model[OpenAI Responses API]
    Index[Booking index in worker] <--> DB
    Index --> Chain[Finalized Concordium reads]
    API --> Chain
    API --> Storage[(Private object storage)]
    Wallet[Participant wallet] -->|presentation| Verifier[Web3 ID verifier]
    Verifier --> Chain
    Verifier -->|signed authorization| Wallet
    Wallet -->|signed transactions| Market[Marketplace contract]
    Market -->|check credential status| Registry[CIS-4 registry]
    Market -->|open case and read outcome| Audit[Audit contract]
    Reviewer[Reviewer wallet] -->|report and vote| Audit
    Signer[Delivery signer] --> Storage
    Signer --> Chain
    Signer -->|signed access receipt| DB
```

The API and worker are two binaries from one backend crate. The wallet registry workspace publishes account-owned auditor terms, lists and qualifications. Its [list directory](../apps/backend/src/booking/registry.rs) records references observed on the configured deployment. The booking index runs in the ordinary worker alongside the agent queues. The delivery profile runs `worker delivery` with its own database and storage permissions. The verifier runs separately with its Ed25519 signing key. The main workspace reaches it through the API’s verifier proxy. The standalone booking wallet can use the verifier directly on the same origin. Local-persona mode supports negotiation and evidence review with synthetic accounts. Public wallet operations require the configured network and deployment pins. [Backend operations](backend-operations.md) · [Workspace modes](workspace.md)

## Which record answers each question?

| Question | Record to read |
| --- | --- |
| What has the specialist published? | The directory offer, qualification profile and sources the specialist chose to share. Publication of an award and a checked source each carry their own provenance. |
| Who can see or change these terms? | The authenticated party’s brief, pinned proposal revision and both owners’ approvals. Private limits, assessments and model permissions are scoped to their owner. |
| Can this request be confirmed? | The current on-chain offer, registry, booking and calendar, the fresh wallet proof and the deposits. The marketplace contract enforces confirmation in one transaction. |
| What happened after funding? | The index records the most recent finalized state the worker has observed. Private file access rechecks the current booking and case assignment before releasing bytes. |
| Who decides a dispute and who pays? | The audit contract records the decision or agreed closure. The marketplace checks it against the booking and computes the withdrawal credits. |

## What changes state

The marketplace publishes specialty recommendations with links to the awarding organizations. Specialists can display Web3 ID programmes or external awards in their own profiles. Buyers and agents can inspect those claims, compare current registry evidence with official issuer information and choose an independent programme. The buyer's funded request fixes that choice. [Qualification discovery](web3-id-credentials.md)

On submission the contract checks that the chosen issuer registry still matches the agreed module, issuer key, credential type and schema. It then records the full price and the client's dispute deposit as separate reserves. The request remains pending and uses no capacity. On specialist confirmation the contract checks authority, current credential status, available hours, and the specialist's own dispute deposit. One transaction reserves that deposit, allocates the hours, and confirms the booking. If a check fails, the request and its existing reserves stay as they were.

The Rust verifier reads the selected award, issuer and schema at a finalized block. With the specialist's consent it verifies the wallet presentation and signs a short-lived authorization for the exact request. The marketplace reads the CIS-4 issuer, schema, holder entry and status again when confirming. [Web3 ID verification](../services/web3id-verifier/README.md)

The work-enabled funding transaction fixes the independent delivery signer, review period and correction limit. Specialist submission anchors one content digest under the active agreement. A valid access receipt starts review when recorded on chain. The buyer can accept that version or request a correction within the agreed limit. An amendment combines the specialist's proposal with the buyer's approval and exact surcharge, then updates the remaining work and calendar atomically.

Explicit acceptance, a bilateral settlement, or application of a final independent verdict determines individual credits. For an unresolved fallback the parties can approve a replacement within the remaining fee budget. A compromise or late acceptance splits incurred audit fees equally, with the specialist paying the odd microCCD. Each payee withdraws their own credit. Historic modules retain their original state and ABI. Module deployment and a funded public Testnet exercise remain separate operator actions. [Execution and compatibility](../contracts/marketplace/README.md#delivery-and-settlement)

[Concept](concept.md) · [How It Works](how-it-works.md)
