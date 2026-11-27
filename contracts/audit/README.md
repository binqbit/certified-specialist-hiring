# Audit contract

The audit contract registers reviewers, quotes panels and decides binary questions for other Concordium contracts. It owns cases, individual reports, voting rounds and final verdicts. Each consuming contract selects the audit instance and controls its own records and funds. The Concordium contract identifier remains `auditor_registry` for existing registry callers. A new instance starts with an empty initialization parameter. [Build both contracts and run the local Wasm tests](../marketplace/README.md#build-and-test-locally)

## Registration and lists

| Entry point | Operation |
| --- | --- |
| `setAuditor` | A Concordium account registers itself or publishes a new revision of its terms. Supply a positive, increasing revision, three integer micro-CCD rates, a nonzero digest of the published terms, and an active flag. Setting the flag to false closes the auditor to new quotes. |
| `publishList` | Any account publishes a named list of registered auditors. Its account and its chosen numeric list ID identify the list. An update supplies a higher revision. Subscribers can continue using a previous revision. |
| `viewAuditor`, `viewAuditorRevision` | Read current rates by account, or the rates and terms digest at a particular revision. |
| `viewListRevision`, `viewList`, `hasList` | Find the latest revision by publisher and list ID, retrieve a named revision and its members, or check that it exists. |
| `quotePanel` | Read the quote for the requested list revision, ordered panel, threshold and fallback. This read uses the current terms of each selected auditor. |

Each publisher controls its own list IDs. Each auditor controls its own terms. Account aliases resolve to the same identity. A revision is immutable once published. Discovery clients can index the `AuditorPublished` and `ListPublished` events and read the referenced revisions. A list can hold up to 128 distinct registered accounts. List names allow up to 80 UTF-8 bytes.

## Choosing and pricing a panel

The specialist selects one exact list revision in the offer. The client selects 1–32 active main reviewers and one other active auditor as fallback from that revision. The threshold must be between a strict majority of the original panel and unanimity. For example, a five-person panel permits thresholds of three, four or five. The fallback occupies a separate role and contributes no vote to this threshold.

Every auditor quotes three fees in micro-CCD. For each main reviewer, add their first-round fee and their repeat-round fee. For the fallback, add only their fallback fee. The result is the arbitration budget each party must cover before work begins. A published zero rate is allowed. The consuming contract holds the funds and pays the earned fees.

The quote records the list reference, ordered members, threshold, fallback, each auditor's terms revision, rates and terms digest, both panel-round totals and the full budget. The marketplace records the full quote and checks the buyer's expected digest on submission. The specialist confirms the same stored terms. The agreed snapshot supplies the panel for the case even if reviewers later change their rates or close to new work. [Booking and quote digest](../marketplace/README.md#binding-the-panel-to-a-booking)

## Opening a case from another contract

A consuming contract calls `openCase(OpenCase)` with a local ID, a commitment to the subject/version, a question hash, an evidence hash, the two parties, the agreed panel and four review windows. It authorizes the opening in its own domain. The audit contract takes the caller's contract address from the chain and returns `CaseKey {consumer, id}`. Two applications can independently use the same local ID. A second opening under the same key rejects. The consuming contract can recover the existing question with `viewCase` after losing a transaction receipt.

Each question commits to the exact yes/no proposition and disputed clause. Parties and reviewers exchange original material privately. On chain, the parties' identities, membership, votes and hashes are public. Reading a case or a hash grants no access to the underlying file.

| Audit entry point | Authorized action |
| --- | --- |
| `respondCase` | The respondent records the hash of their response during the response window. |
| `submitReview` | A named main reviewer submits one answer and a nonzero report hash per round. Choices are `Yes`, `No` and `Insufficient`. |
| `submitFallback` | The agreed fallback arbitrator submits a binary decision and their report hash during the fallback window. |
| `agreeSettlement`, `withdrawSettlement` | Either party may propose terms or counter with a different digest. In an ordinary case a matching endorsement by the other party settles it before a verdict. The proposer may withdraw a pending offer. Governed cases take endorsements through the consuming contract. |
| `viewCase`, `viewReview`, `viewVerdict` | Anyone can read the effective phase and case history, a specific auditor's submitted review for a given round, or the final verdict from this contract. |

Window lengths are positive millisecond durations supplied by the consumer under its agreed policy. The case first allows time for the respondent. In each panel round, K matching answers from the original N decide the question immediately. The repeat round starts with fresh vote counts. If everyone reports without reaching K, the case moves to the next phase as soon as the last report is recorded. A missed deadline also advances the phase, and a late reader sees the phase evaluated at chain time. At the exact deadline, the next window applies. After a second inconclusive round only the fallback may decide. If the fallback also misses their window, the case remains unresolved and the parties can settle or jointly appoint a replacement.

A final `AuditVerdict` identifies the full case key, subject, question, binary answer and its source (panel round or fallback account). The audit contract emits `VerdictIssued`. `viewVerdict` returns `None` for cases without a verdict, including settlements. Read `viewCase` to distinguish open, unresolved, settled or absent cases. Each consumer interprets the decision under its own agreement and controls its payments.

### Replacement after an unresolved case

Each party calls `agreeReplacement` with the same independent auditor, published terms revision, exact fallback fee and positive review window. Use `viewReplacement` for the current proposal revision and active appointment. A new proposal supersedes the older candidate. Only its proposer may withdraw it. The second consent checks current terms and availability again. Panel members, the original fallback, prior replacement appointees and the two parties are excluded. The appointed auditor uses `submitFallback` during their window. A missed window returns the case to `Unresolved`.

A consumer that handles financial claims calls `openGovernedCase`. Each new appointment checks the consumer’s fee limit through `viewReplacementLimit` before the pair can authorize it. The consumer validates the amounts and records each owner’s settlement consent through `agreeConsumerSettlement`. It can register a single closure digest at opening, for example the client’s later acceptance of the same delivery in a silence-only case. Once a verdict or settlement finalizes, a competing closure rejects. `viewCaseActivity` identifies actual reports for each round and the fallback or replacement responsible for a final report. The consumer calculates payments from this record and its agreed fees.
