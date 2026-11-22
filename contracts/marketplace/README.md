# Concordium booking contract

The contract reserves native CCD for a booking request and allocates the specialist's hours at confirmation. Submission binds the client's selected panel and fee schedule from the auditor registry. Confirmation checks a verifier-signed attestation for the exact request and reads the credential's current status from a separate, pinned CIS-4 registry in the same transaction.

## Build and test locally

To run the contracts, verifier and wallet tests together in Docker, use the [local contract environment](../../README.md#run-the-local-contract-environment).

Install Rust through rustup. The repository toolchain file selects Rust 1.99.1 and the `wasm32v1-none` target. From the repository root, install the pinned Concordium CLI and build and test the contract.

```sh
cargo install --locked --version 5.0.0 cargo-concordium
mkdir -p target/concordium
for contract in audit marketplace
do
  (cd "contracts/$contract" && cargo concordium build --skip-wasm-opt \
    --out "../../target/concordium/$contract.wasm.v1" \
    --schema-out "../../target/concordium/$contract.schema.bin" -- --locked) || exit 1
done
cargo test --workspace --locked
```

The integration tests run both compiled contracts and the included upstream CIS-4 credential registry in Concordium's local Wasm engine. The registry fixture's source, checksum, license, and rebuild procedure are recorded alongside the binary. [CIS-4 test fixture](../../tests/fixtures/cis4/README.md)

## Booking lifecycle

1. The specialist makes ordinary minutes available on specific days and publishes an offer revision naming a specific version of a trusted auditor list.
2. The client selects a qualification and issuer, a panel, threshold and fallback, and submits the agreed terms against the current offer revision. The client attaches the full work price and their dispute deposit. Before accepting either amount, the contract checks the issuer registry against the chosen policy, the panel quote against the agreed rates, and the calendar for sufficient ordinary capacity. It records both amounts separately and leaves the minutes available.
3. The specialist confirms the same terms with the exact specialist deposit and a fresh attestation. The contract validates the actor, terms, time, attestation nonce, CIS-4 status, and current capacity, then reserves the minutes and the deposit together. A rejected update preserves the request, both client reserves, and capacity.
4. The client may withdraw a pending request before it expires. At expiry, any account can close it. In this local release, either action returns the full work price and the client's dispute deposit to the client in the same transaction. The proposed dispute policy for a later deployment is a separate decision.

The same specialist can publish many days of availability. Each civil day has a fixed UTC interval once published. Updating availability sets its free minutes and preserves confirmed reservations. Allocation proceeds backward from the deadline and skips exhausted or elapsed days. An unpublished day contributes zero ordinary minutes. The deadline can fall on that day when earlier dates cover the work and the deadline fits the known boundaries of neighboring dates. A specialist can cover a pending request’s shortfall with explicit overtime on published dates, including dates with zero free minutes. Those extra minutes belong only to that request.

## Contract interface

The Concordium contract name is `marketplace`. The build exports the schema for encoding parameters and decoding return values, events, and typed rejections. Amounts are integer micro-CCD. All timestamps are UTC milliseconds since the Unix epoch. Day keys count civil dates from 1970-01-01. The submitted day range is inclusive and limited to 366 days. Pending requests live for up to 48 hours from submission and expire by their delivery deadline.

Initialization takes a `Config` that pins the network genesis hash, verifier Ed25519 key, auditor registry address and auditor module reference. The qualification catalogue starts empty. Anyone can publish an immutable CIS-4 policy with its registry instance and module, issuer key, credential type, SHA-256 of the schema and qualification code. Publication checks the registry pins. The buyer decides which issuer has authority for their request. The policy ID is SHA-256 over the raw prefix `CSH:qualification:v1` followed by the Concordium ABI serialization of `QualificationPolicy`. Accounts use canonical aliases (alias 0).

| Entry point | Parameter and authority |
| --- | --- |
| `setDayAvailability` | `DayAvailability` with the civil day, its UTC start and end, and free minutes. The specialist updates their own availability. |
| `setOffer` | An increasing positive revision, an enabled flag and a trusted list reference (publisher, list ID, revision). Enabling an offer checks that this list version exists in the pinned auditor registry. The specialist updates their own offer. A new request must reference the latest enabled revision. Each pending request retains its submitted agreement. |
| `submitAuditableRequest` | Preferred for bookings that may require an audit. Checks the policy document commitment and all four review windows before accepting funds. Wraps the usual request in `SubmitAuditableRequest`. |
| `submitRequest` | `SubmitRequest` contains a 32-byte request ID, 32-byte salt, the `Terms` and a `PanelSelection`. The client pays the price and their dispute deposit. The terms include the specialist, offer revision, agreement and policy commitments, day window, deadline, expiry, requested minutes, price, both dispute deposits, the expected panel digest and the qualification policy ID the buyer selected. |
| `confirmRequest` | `ConfirmRequest` contains the ID, expected terms digest, verifier attestation, and dated overtime entries sorted by ascending day. An empty list uses ordinary minutes only. The specialist pays their dispute deposit and approves the exact stored request. |
| `withdrawRequest` and `expireRequest` | The 32-byte request ID. Withdrawal requires the client. Expiry is permissionless at or after the request expiry. A booked request follows neither transition. |
| `publishQualification` | Anyone can publish a policy matching a CIS-4 registry. Publishing the same policy again returns the same ID. |
| `listQualifications` and `viewQualification` | Page through IDs in publication order with `{start,limit}` (1–32 per page), then read one policy by ID. |
| `setMyQualifications` and `viewQualifications` | A specialist publishes or replaces their own portfolio with a higher revision. Up to 16 ordered claims may refer to published Web3 ID policies or to an external title, issuer and public verification URL. Anyone can read the profile. Clearing its current contents retains the revision and earlier transactions remain public. |
| `openAuditCase` | A party to a confirmed booking submits the question, evidence and the committed policy parameters. Returns the case key from the pinned audit contract. |
| `viewConfig` | Returns the pinned configuration. |
| `viewOffer` and `viewDay` | Read the current offer for an account or the free and reserved ordinary minutes for an account and civil day. |
| `viewRequest` | Read the committed terms, terms digest, status, separate escrow balances, actual day allocations and the full quoted panel for a request ID. |

The client's payable submission and the specialist's payable confirmation both use native Concordium account authorization. Compute the request ID as SHA-256 of the ASCII bytes `CSH:request:v1` followed by the buyer's canonical 32-byte account address and a fresh 32-byte salt. Keep the same salt and ID throughout retries of that request. Read the original ID and finalized transaction outcome after losing a response. A stored request cannot be funded again using the same ID.

Events identify the affected day, offer or request. An indexer reads the corresponding view at the finalized block to obtain the full day boundaries or booking allocations.

## Binding the panel to a booking

Read the trusted list from the offer. Call `auditor_registry.quotePanel` with that exact list reference, the selected members in order, the vote threshold and the fallback. Compute `Terms.panel_digest` as SHA-256 of the raw ASCII prefix `CSH:panel:v1` followed by the Concordium ABI encoding of the auditor registry address, module reference and returned `PanelQuote`. Registry addresses include both index and subindex. The contract repeats this read during submission. If a selected auditor changes their rates or terms before submission, the old digest fails and the client can review a fresh quote. The buyer and specialist are excluded from both reviewer roles, including their account aliases.

Each party's deposit must cover the selected members' first-round fees, their repeat-round fees and the fallback's fee. The difference between that party's deposit and the quoted arbitration budget is its maximum compensation reserve. For example, if the panel totals 12 CCD for the first round and 8 CCD for the second, and the fallback quotes 5 CCD, the arbitration budget is 25 CCD. Deposits of 35 and 28 CCD cover compensation of up to 10 and 3 CCD respectively. These figures are reserves. Booking does not pay a reviewer.

The request stores the quote at submission. Both parties can inspect the original list revision, accounts, threshold and individual terms through `viewRequest`. Confirmation approves this snapshot even if a publisher subsequently changes its list or a member changes availability. For a confirmed booking, the marketplace passes this frozen panel to the audit contract. Assigned auditors send their reports and votes directly to that contract. [Audit contract interface](../audit/README.md)

## Opening an audit case

Before funding, agree on a policy document and four positive durations in milliseconds for the response, first round, repeat round and fallback. Set `Terms.policy_hash` to SHA-256 over the raw ASCII prefix `CSH:audit-policy:v1`, the 32-byte SHA-256 of the agreed policy document, then those four durations as consecutive little-endian unsigned 64-bit integers. Use `submitAuditableRequest({request, policy_document, windows})` with the same document digest and durations. This entry point checks that the complete schedule fits through the booking deadline plus the review windows, and then uses the ordinary funding logic. The stored terms and confirmation signature retain their v3 encoding.

For example, a client using Node.js can compute the commitment before signing. Choose the window durations with the other party.

```js
import { createHash } from 'node:crypto';

function auditPolicyHash(documentBytes, windows) {
  const documentHash = createHash('sha256').update(documentBytes).digest();
  const times = Buffer.alloc(32);
  ['response_ms', 'first_ms', 'repeat_ms', 'fallback_ms'].forEach((name, i) => {
    times.writeBigUInt64LE(BigInt(windows[name]), 8 * i);
  });
  return createHash('sha256').update('CSH:audit-policy:v1')
    .update(documentHash).update(times).digest('hex');
}
```

After confirmation either party calls `openAuditCase({id, question, evidence, policy_document, windows})`. The question hash identifies the private statement of the disputed clause and the exact yes/no determination being requested. The evidence hash commits to the private evidence package, including delivery or access receipts when available. The marketplace obtains the parties, agreed terms digest, panel, threshold and fallback from the booking and submits them to the pinned audit contract.

The returned `CaseKey` identifies the marketplace instance and a case ID computed as SHA-256 of the raw ASCII prefix `CSH:audit-case:v1`, the 32-byte booking ID, and the 32-byte question commitment. Separate questions have independent verdicts. Either party can recover an existing case using this key. Opening additional questions does not increase the arbitration budget agreed at booking. Read `viewCase`, `viewReview` or `viewVerdict` directly on the audit contract at `Config.auditor_registry`. Opening or deciding a case leaves the booking's reserves in escrow. Existing v3 requests created through `submitRequest` can open a case when the supplied policy and windows match their original commitment. An unrelated opaque digest cannot authorize a new review schedule. Earlier modules must be addressed through their own schema and do not gain the new entry points.

## Credential verification

The holder ID is the Ed25519 public key for this credential. The Rust verifier reads the booking's policy from finalized chain state and verifies a fresh original Web3 ID presentation. The issuer signs commitments to the qualification code and to the specialist's canonical account. The wallet proves these three attributes (the account uses two strings) for one booking challenge. The configured verifier signs the booking authorization only after verifying the cryptographic proof and active registry entry. [Rust verifier and local tests](../../services/web3id-verifier/README.md) · [Issuer onboarding](../../docs/web3-id-credentials.md)

At confirmation the marketplace verifies the signature, checks the current module of the selected registry and reads `credentialStatus`, `issuer`, `registryMetadata` and `credentialEntry` inside the payable transaction. It requires an active credential, the expected issuer key and credential type, the expected holder and exact schema hash in both registry and holder entry. A change or revocation between presentation and confirmation can therefore stop the booking. The node must support contract module reference queries (Protocol 7 or later). The contract trusts the configured verifier for the private attribute proofs. [CIS-4](https://proposals.concordium.com/CIS/cis-4.html)

The terms digest is SHA-256 over the raw ASCII prefix `CSH:terms:v3` followed by the Concordium ABI encoding of the buyer's canonical account address followed by the immutable `Terms` with the specialist's canonical account address. The verifier should read the digest back from the request and cross-check its exact terms before issuing an attestation.

The verifier signs the exact bytes returned by `attestation_message` using Ed25519. Start with the ASCII bytes of `CSH:confirmRequest:v3` and append these fields in order using Concordium ABI serialization.

| Field | Wire encoding |
| --- | --- |
| Network genesis hash | 32 bytes |
| Marketplace instance address | Index and subindex, both little-endian `u64` |
| Qualification policy ID | 32 bytes committing to registry, module, key, type, schema and qualification code |
| Request ID | 32 bytes |
| Terms digest | 32 bytes |
| Credential holder public key | 32 bytes |
| Attestation nonce | 32 bytes |
| Attestation expiry | Little-endian `u64` timestamp in milliseconds |

A portable test vector contains the serialized terms, signing bytes and signature. [Confirmation vector](../../tests/fixtures/confirmation-v3.json)

The domain prefix has no framing bytes or terminator. Sign the bytes directly, including the prefix. At confirmation, both the request and the attestation must still be valid. The attestation's expiry can be up to five minutes ahead of the chain clock. A successful confirmation consumes the nonce.

Use synthetic credentials in local tests. The holder ID appears in the confirmation transaction payload, where it can correlate separate requests. Keep credential presentations, agreement text, and private evidence out of chain parameters and events.

## Deployment scope

This ABI targets a new marketplace instance. Clients of earlier modules must use the matching marketplace schema and v3 signing format for this instance. This increment covers panel selection, funding, qualification, capacity and opening an audit case for a confirmed booking. Local integration tests use disposable accounts and balances. Testnet transactions and Wallet presentations are outside this increment's verification. A confirmed booking holds all three reserves. A funded deployment needs the subsequent delivery, acceptance, and settlement path to close a confirmed booking.
