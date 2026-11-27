# Architecture

A hire has two records that answer different questions. The private workspace records what the participants discussed and which revision they approved. The marketplace contract records what their wallets committed, which hours are reserved and who can withdraw funds. Agreement in the workspace gives the client terms to fund. It does not move money.

```mermaid
flowchart LR
    Client[Client and specialist] --> Workspace[Marketplace workspace]
    Workspace --> API[Marketplace API]
    API <--> Private[(Private workspace records)]
    Agents[Internal agents] <--> Private
    Agents -->|Authorized research or dialogue| Model[Model provider]
    Index[Booking index] -->|Reconcile known requests| Market[Marketplace contract]
    Index --> Private
    Wallet[Participant wallet] -->|Credential presentation| Verifier[Web3 ID verifier]
    Verifier -->|Check pending request| Market
    Verifier -->|Check issuer and credential| Issuer[Issuer registry]
    Verifier -->|Booking authorization| Wallet
    Wallet -->|Fund, confirm and settle| Market
    Market -->|Current credential status| Issuer
    Market -->|Open case and read result| Audit[Audit contract]
    Reviewers[Assigned reviewers] -->|Vote and report commitment| Audit
    API -->|Authorized uploads and reads| Store[(Private work and evidence)]
    Signer[Delivery signer] -->|Read committed bytes| Store
    API -->|Read current booking| Market
    Signer -->|Check submission and recipient| Market
    Signer -->|Signed access receipt| Private
```

## Search and agreement

The client describes the deliverable, acceptance criteria, budget and deadline. Matching compares published offers with that brief. It uses the same finalized observation for the booking settings, capacity and issuer evidence in a comparison. It distinguishes a feasible date, an alternative date, a known blocker and missing evidence. An estimate or a portfolio claim alone cannot establish eligibility to confirm a booking.

Each party has a private agent context. The client can ask for a shortlist with reasons and gaps. The specialist can ask how the work fits their commitments and experience. A participant chooses which sources to share. A checked public page can corroborate a work sample while still leaving its author's identity uncertain.

An invitation freezes the shared brief and offer. Each quote creates a revision. A time-limited grant allows an agent to clarify or propose terms within its owner's limits. The workspace checks those limits again before publication. A specialist's own quote records their approval. An agent-authored quote requires both owners to approve that revision. Changing the quote opens a new decision for both parties. Private budgets and assessments stay with their owner.

## Booking and qualification

Anyone can publish a qualification programme, and specialists can list external awards. The marketplace recommends programmes by specialty. The client decides which issuer and programme this booking must accept.

The client funds the full price and a separate dispute reserve against the agreed terms. While the request is pending the specialist's hours remain available. With the specialist's consent, the verifier checks a wallet presentation against the issuer and the exact request and returns a short-lived authorization. At confirmation the marketplace checks that authorization, the credential's current registry status and the calendar. The specialist's deposit and hours are reserved together. A revoked credential bars a new confirmation. A failed attempt preserves the pending request.

The workspace records wallet attempts so a participant can recover after closing a tab. A background index follows known bookings and records their latest observed finalized state for history and discovery. Actions involving money or private materials consult current finalized records. This matters when a worker has fallen behind or a reviewer assignment has changed.

## Delivery, disputes and payment

Private storage holds the work and case files. The specialist commits the version to the booking. An independent delivery signer checks the committed bytes, the intended recipient and the current agreement before issuing a receipt. Recording the receipt on chain starts review. It establishes that access was made available. The client assesses whether the work meets the criteria.

An included correction creates a new version under the current agreement. An amendment changes the agreed work, deadline or price only once the specialist proposes it and the client approves it with any extra payment. A pending proposal leaves the existing agreement in force.

The audit contract owns reviewer registration, lists, voting, fallback decisions and case closure. Each booking fixes its panel, fees, threshold and fallback. Assigned reviewers receive access to the relevant evidence and submit their reports to the audit contract. The marketplace applies the outcome to that booking's reserves. Explicit acceptance, a mutually agreed settlement or a final ruling creates individual withdrawal credits. Each payee signs their own withdrawal.

[Hiring workflow](how-it-works.md) · [Agent permissions](agent-integration.md) · [Repository map and development](development.md)
