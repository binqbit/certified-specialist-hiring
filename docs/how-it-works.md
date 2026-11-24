# How It Works

## 1. Set up offers and rules

The specialist lists services, daily working capacity, rates, and any premiums for shorter delivery windows. They can close a day to new bookings without taking back hours already committed. The client can set qualification requirements, acceptable issuers, budget preferences, and the limits of their agent's authority. Auditors list their terms separately. The specialist supplies a trusted auditor list; the client chooses the panel from it. Both sides agree on its members, voting threshold, fees, and fallback before work starts.

The marketplace recommends programmes by specialty. Specialists can also publish awards unique to their own practice. Before funding a request, the client or their agent can inspect the issuer, verification source and current registry evidence, then choose the exact Web3 ID policy to require. A profile entry is a claim by its owner. A booking-specific proof establishes that the specialist holds the required credential. [Qualifications and issuer verification](web3-id-credentials.md)

## 2. Turn the brief into a shortlist

The client tells their agent what they need, how soon, and what they can spend. The agent estimates the effort, identifies relevant qualifications, and checks whether the request fits available capacity. Mandatory criteria are filters, not merely ranking signals. The agent explains what each credential covers and may suggest an optional filter or a later deadline. It does not secretly drop a requirement to find a match.

The specialist's agent checks the proposed work against their capabilities and terms. The agents can exchange allowed information, clarify acceptance criteria, and suggest a fixed-price quote and a feasible deadline. If the deal needs authority they do not have, they show the exact proposal to the owner. The shared scope and the same version of the agreement are visible to both parties; private negotiating limits stay private.

## 3. Verify, fund, and book

The applicable qualification is checked when matching and must still be valid when the specialist confirms the booking. The check ties the credential to the specialist, the accepted issuer, and the required scope. If the proof is missing, invalid, or unavailable, a mandatory credential check does not pass.

The agreement records the work, what counts as acceptance, the estimated hours, fixed price, deadline, and the applicable policy versions. At submission, the contract checks the selected issuer registry against the agreed qualification before reserving the client's full price and separate dispute deposit. The hours remain available until the specialist confirms. With that confirmation, the specialist puts up their own dispute deposit and books the required hours in the same transaction. If either the deposit or the hours are insufficient, the request stays pending and the specialist commits neither. Withdrawal or expiry of a pending request returns both the price and the client's deposit in one transaction.

Availability is counted backward from the deadline, skipping days with no hours left. Consider a six-hour request due on Friday. If Friday has two hours free, Thursday is full, and Wednesday has four, the requested capacity fits across Wednesday and Friday. Those are capacity reservations, not a promise to work at particular times. If an earlier deadline does not fit, the agent can propose the earliest feasible alternative. For an existing request that was valid when sent but has since lost capacity, the specialist can explicitly add dated overtime to take responsibility for the shortfall. It does not displace confirmed bookings.

## 4. Deliver and accept

The specialist signs the submission for the exact version of the work. The platform grants private access to the client and separately signs an access receipt for the same version. The agreement record credits delivery only when the two signatures match the version and recipient. This does not prove they downloaded the file or that the work meets the agreed criteria.

Credited access starts the agreed review window, which is 72 hours by default. A credited new version submitted in response to a correction request starts a fresh window; a new link to the same file does not. The client can accept the work, request an included correction, or identify a dispute. Acceptance makes the funds available for the specialist to withdraw. During a review or correction, funds remain reserved. Silence alone does not release them; once the agreed review window expires, the specialist can raise a dispute about the missing response. The client can close that dispute by explicitly accepting the same version before a ruling, provided silence is the only issue.

## 5. Change the agreement without overwriting it

An included correction is not automatically billable. If a request adds scope or changes the deadline, the specialist can send a separate change invoice stating what changes, why an extra fee applies if any, estimated additional hours, and the deadline impact. A deadline-only change can be free. Approval reserves a quoted extra payment if one applies. The original agreement stays in effect until the proposed update is approved and can activate, including the checks for funds and capacity.

## 6. Resolve a dispute against the agreed terms

A dispute identifies the issue, the relevant agreement term, and supporting evidence. For example, the parties might disagree about whether a delivery met a particular acceptance criterion. The platform can confirm which version it made available but does not judge its quality. Only the assigned reviewers get access to the relevant private documents.

Either booking party can open a case. The respondent records the hash of their response with the audit contract. Each assigned reviewer submits their answer and the hash of their private report directly to that contract. The parties reserve separate funds for agreed review fees and any compensation covered by their policies. A panel decision requires the agreed number of matching votes out of the original panel. Missing votes do not lower the threshold. If the panel cannot reach the threshold after the agreed repeat review and the parties do not settle, the preselected fallback arbitrator issues the platform's final decision. The audit contract publishes the final answer to the specific question. Applying the final decision credits the recipients in the marketplace. If the fallback window also elapses, both parties can approve another independent arbitrator within the remaining fee budget, or agree a settlement.

At booking, each party's dispute deposit covers the panel's first-round fees, its separately quoted repeat-round fees and the fallback's fee, plus that party's maximum compensation. The stored quote identifies every reviewer, their terms revision and rates. A later list edit or rate increase leaves that booking's quote intact. [Audit contract](../contracts/audit/README.md)

[Return to the product concept](concept.md).
