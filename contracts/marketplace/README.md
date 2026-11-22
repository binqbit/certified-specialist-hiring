# Concordium booking contract

The contract reserves native CCD for a booking request and allocates the specialist's hours at confirmation. Confirmation checks a verifier-signed attestation for the exact request and reads the credential's current status from a separate, pinned CIS-4 registry in the same transaction.

## Build and test locally

Install Rust through rustup. The repository toolchain file selects Rust 1.99.1 and the `wasm32v1-none` target. From the repository root, install the pinned Concordium CLI and build and test the contract.

```sh
cargo install --locked --version 5.0.0 cargo-concordium
cd contracts/marketplace
mkdir -p ../../target/concordium
cargo concordium build --skip-wasm-opt \
  --out ../../target/concordium/marketplace.wasm.v1 \
  --schema-out ../../target/concordium/marketplace.schema.bin -- --locked
cargo test --locked
```

The integration tests run the compiled marketplace and the included upstream credential registry in Concordium's local Wasm engine. The registry fixture's source, checksum, license, and rebuild procedure are recorded alongside the binary. [CIS-4 test fixture](../../tests/fixtures/cis4/README.md)

## Booking lifecycle

1. The specialist makes ordinary minutes available on specific days and publishes an offer revision.
2. The client submits a request against the current offer revision, commits to the agreement terms, and attaches the full work price plus the client's dispute deposit. The contract verifies ordinary capacity and records both amounts separately. The request is pending and the minutes remain available.
3. The specialist confirms the same terms with the exact specialist deposit and a fresh attestation. The contract validates the actor, terms, time, attestation nonce, CIS-4 status, and current capacity, then reserves the minutes and the deposit together. A rejected update preserves the request, both client reserves, and capacity.
4. The client may withdraw a pending request before it expires. At expiry, any account can close it. In this local release, either action returns the full work price and the client's dispute deposit to the client in the same transaction. The proposed dispute policy for a later deployment is a separate decision.

The same specialist can publish many days of availability. Each civil day has a fixed UTC interval once published. Updating availability sets its free minutes and preserves confirmed reservations. Allocation proceeds backward from the deadline and skips exhausted or elapsed days. An unpublished day contributes zero ordinary minutes. The deadline can fall on that day when earlier dates cover the work. A specialist can cover a pending request’s shortfall with explicit overtime on published dates, including dates with zero free minutes. Those extra minutes belong only to that request.

## Contract interface

The Concordium contract name is `marketplace`. The build exports the schema for encoding parameters and decoding return values, events, and typed rejections. Amounts are integer micro-CCD. All timestamps are UTC milliseconds since the Unix epoch. Day keys count civil dates from 1970-01-01. The submitted day range is inclusive and limited to 366 days. Pending requests live for up to 48 hours from submission and expire by their delivery deadline.

Initialization takes a `Config` with the network's 32-byte genesis hash, the CIS-4 contract address and its module reference, the expected 32-byte scope digest, and the verifier's Ed25519 public key. Set the network field to the genesis hash of the intended chain and keep the configuration alongside the marketplace module and instance addresses. Market operations use canonical account aliases (alias 0).

| Entry point | Parameter and authority |
| --- | --- |
| `setDayAvailability` | `DayAvailability` with the civil day, its UTC start and end, and free minutes. The specialist updates their own availability. |
| `setOffer` | An increasing positive revision and an enabled flag. The specialist updates their own offer. A new request must reference the latest enabled revision. Each pending request retains its submitted agreement. |
| `submitRequest` | `SubmitRequest` contains a 32-byte request ID, 32-byte salt, and the `Terms`. The client pays the price and their dispute deposit. The terms include the specialist, offer revision, agreement and policy commitments, day window, deadline, expiry, requested minutes, price, and both dispute deposits. |
| `confirmRequest` | `ConfirmRequest` contains the ID, expected terms digest, verifier attestation, and dated overtime entries sorted by ascending day. An empty list uses ordinary minutes only. The specialist pays their dispute deposit and approves the exact stored request. |
| `withdrawRequest` and `expireRequest` | The 32-byte request ID. Withdrawal requires the client. Expiry is permissionless at or after the request expiry. A booked request follows neither transition. |
| `viewConfig` | Returns the pinned configuration. |
| `viewOffer` and `viewDay` | Read the current offer for an account or the free and reserved ordinary minutes for an account and civil day. |
| `viewRequest` | Read the committed terms, terms digest, status, separate escrow balances, and actual day allocations for a request ID. |

The client's payable submission and the specialist's payable confirmation both use native Concordium account authorization. Compute the request ID as SHA-256 of the ASCII bytes `CSH:request:v1` followed by the buyer's canonical 32-byte account address and a fresh 32-byte salt. Keep the same salt and ID throughout retries of that request. Read the original ID and finalized transaction outcome after losing a response. A stored request cannot be funded again using the same ID.

Events identify the affected day, offer or request. An indexer reads the corresponding view at the finalized block to obtain the full day boundaries or booking allocations.

## Credential verification

The credential holder ID is the Ed25519 public key issued for the credential. The issuer establishes its link to the specialist's Concordium account. An off-chain verifier must check the Wallet presentation for the expected challenge, scope, issuer, and account binding before it signs the short-lived request attestation. At confirmation the marketplace checks the attestation and calls the configured registry's read-only `credentialStatus` entry point. Only `Active` can confirm a booking. The registry can revoke a credential and prevent new confirmations while earlier bookings retain their state. [CIS-4 status specification](https://proposals.concordium.com/CIS/cis-4.html#credentialstatus)

The marketplace pins the registry address, registry module reference, scope digest, and verifier key at initialization. Confirmation checks the registry instance's current module reference before reading credential status. That query requires Concordium Protocol 7 or later. Within the pinned module, the issuer controls credential issuance and revocation. The marketplace relies on the verifier to check the presentation and scope.

The terms digest is SHA-256 over the Concordium ABI encoding of the buyer's canonical account address followed by the immutable `Terms` with the specialist's canonical account address. The verifier should read the digest back from the request and cross-check its exact terms before issuing an attestation.

The verifier signs the exact bytes returned by `attestation_message` using Ed25519. Start with the ASCII bytes of `CSH:confirmRequest:v1` and append these fields in order using Concordium ABI serialization.

| Field | Wire encoding |
| --- | --- |
| Network genesis hash | 32 bytes |
| Marketplace instance address | Index and subindex, both little-endian `u64` |
| Registry instance address | Index and subindex, both little-endian `u64` |
| Expected scope digest | 32 bytes |
| Request ID | 32 bytes |
| Terms digest | 32 bytes |
| Credential holder public key | 32 bytes |
| Attestation nonce | 32 bytes |
| Attestation expiry | Little-endian `u64` timestamp in milliseconds |

A portable test vector contains the serialized terms, signing bytes and signature. [Confirmation vector](../../tests/fixtures/confirmation-v1.json)

The domain prefix has no framing bytes or terminator. Sign the bytes directly, including the prefix. At confirmation, both the request and the attestation must still be valid. The attestation's expiry can be up to five minutes ahead of the chain clock. A successful confirmation consumes the nonce.

Use synthetic credentials in local tests. The holder ID appears in the confirmation transaction payload, where it can correlate separate requests. Keep credential presentations, agreement text, and private evidence out of chain parameters and events.

## Deployment scope

This increment covers funding, qualification, and capacity for a booking. Local integration tests use disposable accounts and balances. Testnet transactions and Wallet presentations are outside this increment's verification. A confirmed booking holds all three reserves. A funded deployment needs the subsequent delivery, acceptance, and settlement path to close a confirmed booking.
