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
    Auditors[Auditors and list publishers] --> Registry[Auditor registry]
    Registry -->|List revision and panel quote| Contract
    Terms --> Contract
    Specialist --> Delivery[Private delivery service]
    Delivery --> Client
    Delivery --> Contract
    Terms --> Case[Private case workspace]
    Delivery --> Case
    Case --> Panel[Assigned auditors or fallback]
    Panel --> Contract
```

Read this diagram as a map of responsibilities, not as a sequence that every booking follows. The client and specialist agents exchange permitted terms. The qualification verifier and registry support the booking check. Delivery goes privately to the client, and the marketplace contract records its verified access receipt. Only a disputed engagement goes to the case workspace and assigned reviewers.

| Component | What it controls | What it does not decide |
| --- | --- | --- |
| Client and specialist agents | Each applies its owner's private policies, proposes terms, and escalates when information or authority is missing. | The agents do not set a qualification standard by themselves, or acquire spending or signing authority by seeing a policy. |
| Issuer and credential verification | The issuer issues or revokes a credential. Verification checks that it belongs to the specialist, comes from an accepted issuer, and covers the required work. | A credential is not a rating, a guarantee of quality, or a payment authorization. |
| Auditor registry | Accounts publish their own tariffs and curate independent, versioned lists. The registry quotes the selected panel and fallback. The marketplace checks this quote when the client funds a request. | Assignment to a particular case, private evidence access and payouts require separate actions. |
| Concordium marketplace contract | Records agreed commitments, checks current credential status at confirmation, allocates capacity, reserves funds, and records which party can withdraw an agreed amount. | The contract does not inspect a work file, read private policies, or decide whether the result is good. |
| Private delivery | Grants the intended recipient access to the exact version and attests to that access in a receipt. | A receipt is not evidence of a download, approval, or quality. |
| Private case workspace and independent reviewers | Keeps the agreed materials accessible to assigned reviewers. The agreed panel or fallback decides the case; the contract applies the authorized outcome. | The platform does not vote, and a reviewer cannot inspect an unrelated case. |

## Where information goes

- **Negotiation:** private budgets, internal workload, portfolio material, and draft discussions stay with the authorized parties. Agents share only permitted facts and proposal terms.
- **Commitment:** the shared record identifies the agreement and rule versions, booking and money states, and fingerprints of anchored material. A fingerprint allows later comparison; it does not publish the document.
- **Delivery and disputes:** the platform holds the work and evidence privately. The client gets access to the relevant work version. If a dispute opens, assigned reviewers see the relevant materials and compare them with the recorded fingerprints.

## What changes state

The marketplace publishes specialty recommendations with links to the awarding organizations. Specialists can display Web3 ID programmes or external awards in their own profiles. Buyers and agents can inspect those claims, compare current registry evidence with official issuer information and choose an independent programme. The buyer's funded request fixes that choice. [Qualification discovery](web3-id-credentials.md)

On submission the contract records the full price and the client's dispute deposit as separate reserves. The request remains pending and uses no capacity. On specialist confirmation the contract checks authority, current credential status, available hours, and the specialist's own dispute deposit. One transaction reserves that deposit, allocates the hours, and confirms the booking. If a check fails, the request and its existing reserves stay as they were.

The Rust verifier reads the selected award, issuer and schema at a finalized block. With the specialist's consent it verifies the wallet presentation and signs a short-lived authorization for the exact request. The marketplace reads the CIS-4 issuer, schema, holder entry and status again when confirming. [Web3 ID verification](../services/web3id-verifier/README.md)

Later, proof of access starts review. Explicit acceptance, or an applicable settlement or ruling, determines the funds available for withdrawal. A status label, an agent response, and an actual withdrawal are separate events.

[Concept](concept.md) · [How It Works](how-it-works.md)
