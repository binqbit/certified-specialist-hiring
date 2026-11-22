# Auditor registry

`auditor_registry` is a Concordium contract for auditors to publish their rates, for independent publishers to curate lists, and for clients to quote a panel from the list their specialist trusts. Each marketplace instance pins the registry address and module reference. Initialize the registry with an empty parameter. [Build both contracts and run the local Wasm tests](../marketplace/README.md#build-and-test-locally)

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

Every auditor quotes three fees in micro-CCD. For each main reviewer, add their first-round fee and their repeat-round fee. For the fallback, add only their fallback fee. The result is the arbitration budget each party must cover before work begins. A published zero rate is allowed. The registry takes no custody of funds.

The quote records the list reference, ordered members, threshold, fallback, each auditor's terms revision, rates and terms digest, both panel-round totals and the full budget. The marketplace records the full quote and checks the buyer's expected digest on submission. The specialist confirms the same stored terms. Selection records the parties' agreement on who could hear a future dispute. Case acceptance, evidence access, votes and payments require later case handling. [Booking and quote digest](../marketplace/README.md#binding-the-panel-to-a-booking)
