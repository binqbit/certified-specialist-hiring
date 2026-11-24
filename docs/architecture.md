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
    Verifier --> Terms
    Verifier --> Contract[Concordium marketplace contract]
    Cred --> Contract
    Auditors[Auditors and list publishers] --> Audit[Audit contract]
    Audit -->|List revision and panel quote| Contract
    Contract -->|Open case with agreed panel and policy| Audit
    Terms --> Contract
    Specialist --> Delivery[Private delivery service]
    Delivery --> Client
    Delivery --> Contract
    Terms --> Case[Private case workspace]
    Delivery --> Case
    Case --> Panel[Assigned auditors or fallback]
    Panel -->|Report and vote| Audit
    Audit -->|Final verdict| Consumer[Buyer, specialist or consuming application]
```

The marketplace owns bookings and escrow. The audit contract owns reviewer registration, lists, case proceedings and final verdicts. Anyone can read a verdict directly from the audit contract using the originating contract address and case ID. Delivery receipts and the allocation and withdrawal of funds after confirmation are later stages.

The Rust backend prepares separate client and specialist negotiation contexts and validates each proposed agent action before it can enter the shared quote history. Owners can already exercise these controls in their workspace. Model execution and automated candidate selection are subsequent integration steps. [Internal negotiation API](agent-integration.md)

| Component | What it controls | What it does not decide |
| --- | --- | --- |
| Client and specialist agents | Each applies its owner's private policies, proposes terms, and escalates when information or authority is missing. | The agents do not set a qualification standard by themselves, or acquire spending or signing authority by seeing a policy. |
| Issuer and credential verification | The issuer issues or revokes a credential. Verification checks that it belongs to the specialist, comes from an accepted issuer, and covers the required work. | A credential is not a rating, a guarantee of quality, or a payment authorization. |
| Audit contract | Registers auditors, quotes panels and handles cases opened by consumer contracts. It records responses and reports, counts votes for each round, validates fallback authority and publishes the final verdict. | The consuming application gives that ruling its business meaning and controls any funds. |
| Concordium marketplace contract | Records agreed commitments, checks current credential status at confirmation, allocates capacity, holds funds, and opens an audit case against the terms of a confirmed booking. | The contract does not inspect a work file, read private policies, or decide whether the result is good. |
| Private delivery | Grants the intended recipient access to the exact version and attests to that access in a receipt. | A receipt is not evidence of a download, approval, or quality. |
| Private case workspace and independent reviewers | Keeps the agreed materials accessible to assigned reviewers. Reviewers send their findings to the audit contract. The files stay in the private workspace. | The platform does not vote, and a reviewer cannot inspect an unrelated case. |

## Where information goes

- **Negotiation:** private budgets, internal workload, portfolio material, and draft discussions stay with the authorized parties. Agents share only permitted facts and proposal terms.
- **Commitment:** the shared record identifies the agreement and rule versions, booking and money states, and fingerprints of anchored material. A fingerprint allows later comparison; it does not publish the document.
- **Delivery and disputes:** the platform holds the work and evidence privately. The client gets access to the relevant work version. If a dispute opens, assigned reviewers see the relevant materials and compare them with the recorded fingerprints.

## What changes state

The marketplace publishes specialty recommendations with links to the awarding organizations. Specialists can display Web3 ID programmes or external awards in their own profiles. Buyers and agents can inspect those claims, compare current registry evidence with official issuer information and choose an independent programme. The buyer's funded request fixes that choice. [Qualification discovery](web3-id-credentials.md)

On submission the contract checks that the chosen issuer registry still matches the agreed module, issuer key, credential type and schema. It then records the full price and the client's dispute deposit as separate reserves. The request remains pending and uses no capacity. On specialist confirmation the contract checks authority, current credential status, available hours, and the specialist's own dispute deposit. One transaction reserves that deposit, allocates the hours, and confirms the booking. If a check fails, the request and its existing reserves stay as they were.

The Rust verifier reads the selected award, issuer and schema at a finalized block. With the specialist's consent it verifies the wallet presentation and signs a short-lived authorization for the exact request. The marketplace reads the CIS-4 issuer, schema, holder entry and status again when confirming. [Web3 ID verification](../services/web3id-verifier/README.md)

Later, proof of access starts review. Explicit acceptance, or an applicable settlement or ruling, determines the funds available for withdrawal. A status label, an agent response, and an actual withdrawal are separate events.

[Concept](concept.md) · [How It Works](how-it-works.md)
