# Architecture

The marketplace separates negotiation, credential verification, commitments, and private evidence. Each component answers a different question: what the parties ask for, who qualifies, what both sides commit to, and what they can prove about delivery or a dispute.

## Component relationships

```mermaid
flowchart LR
    Client[Client] --> CA[Client agent]
    Specialist[Specialist] --> SA[Specialist agent]
    CA --> Terms[Shared proposal and agreement]
    SA --> Terms
    Wallet[Specialist Wallet] -->|Web3 ID proof for booking challenge| Verifier
    Issuer[Credential issuer] --> Cred[Concordium credential registry]
    Cred --> Verifier[Qualification verification]
    Verifier -->|Signed booking authorization through specialist wallet| Contract[Concordium marketplace contract]
    Cred --> Contract
    Auditors[Auditors and list publishers] --> Audit[Audit contract]
    Audit -->|List revision and panel quote| Contract
    Contract -->|Open case with agreed panel and policy| Audit
    Terms --> Contract
    Specialist --> Delivery[Private delivery service]
    Delivery --> Client
    Delivery -->|Signed access receipt submitted in a transaction| Contract
    Terms --> Case[Private case workspace]
    Delivery --> Case
    Case --> Panel[Assigned auditors or fallback]
    Panel -->|Report and vote| Audit
    Audit -->|Final verdict or joint settlement| Contract
    Contract -->|Withdraw claimable credit| Parties[Credited parties and reviewers]
```

The marketplace owns booked capacity, versioned work agreements, escrow reserves and individual withdrawal credits. The separate audit contract owns registration, priced lists, case proceedings, replacement selection and the final decision. A consuming application identifies a case with its originating contract address and case ID. The marketplace reads that outcome to settle the corresponding work claim. [Marketplace contract](../contracts/marketplace/README.md) · [Audit contract](../contracts/audit/README.md)

| Component | Responsibility |
| --- | --- |
| React workspace and wallet adapter | Present private briefs, candidate evidence, negotiation, funding and work actions. The wallet independently decodes binding parameters, checks deployment pins and asks the account holder to sign. |
| Rust API and PostgreSQL | Store revisioned briefs, offers, participant permissions, shared quotes, owner approvals, private review requests and idempotent receipts. A participant gets an owner-scoped view. |
| First-party worker | Calls the OpenAI Responses API for an owner-requested brief draft, candidate analysis, private invitation assessment or negotiation turn. Executes validated actions under the owner’s current mandate, resumes leased jobs after interruption and refreshes finalized booking state. The OpenAI key is scoped to this worker. |
| Issuer and Web3 ID verifier | An issuer maintains a CIS-4 credential registry. The verifier checks the holder's account-linked presentation and signs the exact booking authorization. The marketplace rechecks current credential status. |
| Private object storage and access signer | Store private content under deployment, proposal, agreement and digest. A separate signer checks the current recipient, work state, committed signing key and object contents before signing the access receipt. The wallet can submit that receipt to the marketplace. |
| Reviewer workspace | Uses finalized case assignments to authorize access to the referenced case materials. Reviewers submit their own signed transactions to the audit contract. |

## Where information goes

- **Negotiation:** private budgets, internal workload, portfolio material, and draft discussions stay with the authorized parties. Agents share only permitted facts and proposal terms.
- **Commitment:** the shared record identifies the agreement and rule versions, booking and money states, and fingerprints of anchored material. A fingerprint allows later comparison; it does not publish the document.
- **Delivery and disputes:** the platform holds the work and evidence privately. The client gets access to the relevant work version. If a dispute opens, assigned reviewers see the relevant materials and compare them with the recorded fingerprints.

## What changes state

The marketplace publishes specialty recommendations with links to the awarding organizations. Specialists can display Web3 ID programmes or external awards in their own profiles. Buyers and agents can inspect those claims, compare current registry evidence with official issuer information and choose an independent programme. The buyer's funded request fixes that choice. [Qualification discovery](web3-id-credentials.md)

On submission the contract checks that the chosen issuer registry still matches the agreed module, issuer key, credential type and schema. It then records the full price and the client's dispute deposit as separate reserves. The request remains pending and uses no capacity. On specialist confirmation the contract checks authority, current credential status, available hours, and the specialist's own dispute deposit. One transaction reserves that deposit, allocates the hours, and confirms the booking. If a check fails, the request and its existing reserves stay as they were.

The Rust verifier reads the selected award, issuer and schema at a finalized block. With the specialist's consent it verifies the wallet presentation and signs a short-lived authorization for the exact request. The marketplace reads the CIS-4 issuer, schema, holder entry and status again when confirming. [Web3 ID verification](../services/web3id-verifier/README.md)

The work-enabled funding transaction fixes the independent delivery signer, review period and correction limit. Specialist submission anchors one content digest under the active agreement. A valid access receipt starts review when recorded on chain. The buyer can accept that version or request a correction within the agreed limit. An amendment combines the specialist's proposal with the buyer's approval and exact surcharge, then updates the remaining work and calendar atomically.

Explicit acceptance, a bilateral settlement, or application of a final independent verdict determines individual credits. For an unresolved fallback the parties can approve a replacement within the remaining fee budget. A compromise or late acceptance splits incurred audit fees equally, with the specialist paying the odd microCCD. Each payee withdraws their own credit. Historic modules retain their original state and ABI. Module deployment and a funded public Testnet exercise remain separate operator actions. [Execution and compatibility](../contracts/marketplace/README.md#delivery-and-settlement)

[Concept](concept.md) · [How It Works](how-it-works.md)
