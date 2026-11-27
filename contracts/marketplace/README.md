# Marketplace contract

The Concordium contract `marketplace` reserves calendar capacity and native CCD, checks the client’s chosen qualification, and settles an agreement after delivery, mutual settlement or adjudication. The independent audit contract records reports and issues verdicts. [Audit contract](../audit/README.md)

## Build and test locally

The Compose test profile builds both contracts and runs the verifier, wallet and settlement scenarios against their compiled Wasm. Use it for the complete integration check. [Run the contract suite](../../docs/development.md#run-the-contract-suite)

To generate the module and ABI files on the host, install the repository toolchain through rustup and run these commands from the repository root.

```sh
cargo install --locked --version 5.0.0 cargo-concordium
mkdir -p target/concordium
for contract in audit marketplace
do
  (cd "contracts/$contract" && cargo concordium build --skip-wasm-opt \
    --out "../../target/concordium/$contract.wasm.v1" \
    --schema-out "../../target/concordium/$contract.schema.bin" -- --locked) || exit 1
done
cargo test --locked -p marketplace -p audit
```

Use the generated schema for the deployed module when encoding calls or decoding events, views and rejections. Amounts are integer micro-CCD, timestamps are UTC milliseconds and civil day keys count dates from 1970-01-01.

## Booking lifecycle

1. The specialist publishes ordinary free minutes with `setDayAvailability` and selects a versioned auditor list with `setOffer`. A day’s UTC boundaries stay fixed after publication. A new availability update changes its free minutes and preserves prior reservations.
2. For an agreement with delivery and payouts, the client funds through **`submitWorkRequest`**. The request identifies the latest enabled offer, exact qualification policy, agreement, work and dispute policies, dates, effort, fixed price, both deposits and panel quote. The call takes the price and the buyer’s deposit. It checks ordinary capacity without reserving it. Each request spans at most 366 civil days and expires by the earlier of its deadline and 48 hours from submission.
3. The specialist calls `confirmRequest` with the stored terms digest, fresh attestation and exact specialist deposit. The contract checks the live credential and capacity and reserves the funds and hours atomically. It allocates ordinary minutes backward from the deadline. The specialist can cover a shortfall with positive overtime on distinct published, unelapsed dates within the booking, supplied in ascending order.
4. The buyer can call `withdrawRequest` before a pending request expires. At or after expiry anyone can call `expireRequest`. Either action refunds the work price and the buyer’s entire deposit directly.
5. For a confirmed booking, read `viewRequest` for the original agreement, quoted panel, allocations and reserves. Read `viewWork` for the active agreement, amended schedule, delivery, dispute and settlement. Read `viewOffer`, `viewDay` or the bounded `viewBookingCalendar` when preparing a booking.

The request ID is SHA-256 over the raw ASCII prefix `CSH:request:v1`, the buyer’s canonical 32-byte account and a fresh 32-byte salt. Reuse that ID when recovering an interrupted transaction. The contract accepts only one funding under that ID.

## Binding the panel to a booking

Call `auditor_registry.quotePanel` with the offer’s exact list revision, ordered panel, threshold and fallback. The panel digest is SHA-256 over the prefix `CSH:panel:v1` and the Concordium ABI encoding of the audit instance address, module reference and returned panel quote. The contract recomputes it on funding. Changes to rates before funding require a fresh quote. Changes after funding have no effect on this booking.

Each party covers the panel’s first-round fees, its separate repeat-round fees and the fallback fee, plus any compensation they may owe under the agreement. The buyer and specialist, including their account aliases, are excluded from reviewer roles.

## Credential verification

Anyone may publish a CIS-4 policy with `publishQualification`. A policy commits to a registry instance and module, issuer key, credential type, schema hash and qualification code. Read policies with `listQualifications` and `viewQualification`. The buyer chooses one for the booking. A specialist may also publish up to 16 Web3 ID or external claims through `setMyQualifications`. Public claims help discovery. Confirmation requires a booking-specific holder proof. [Issuer and qualification guide](../../docs/web3-id-credentials.md)

The verifier checks the wallet presentation and signs an authorization. In the same transaction as the deposit and allocation, the contract verifies the signature, registry module, issuer, schema and holder entry, and requires active CIS-4 status. A change between proving and signing can prevent confirmation. The holder public key appears in the transaction and may link bookings. The presentation and original documents stay off chain. [Verifier protocol](../../services/web3id-verifier/README.md)

For an independent encoder, hash or sign the following byte sequences. Each prefix is raw ASCII without a length or terminator. Subsequent fields use Concordium ABI serialization, with canonical alias-zero party accounts. The verifier signs the confirmation bytes directly with Ed25519.

| Commitment | Prefix | Fields in order |
| --- | --- | --- |
| Qualification policy ID | `CSH:qualification:v1` | Qualification policy |
| Terms digest | `CSH:terms:v3` | Buyer, immutable terms |
| Confirmation authorization | `CSH:confirmRequest:v3` | Genesis hash, marketplace address, qualification policy ID, request ID, terms digest, holder key, nonce, expiry |
| Work policy digest | `CSH:work-policy:v1` | Private policy document digest, audit windows, work policy |

A usable authorization has a fresh nonce and expires within five minutes of chain time. The booking must also remain pending and unexpired. [Confirmation test vector](../../tests/fixtures/confirmation-v3.json)

## Delivery and settlement

| Action | Required authority and result |
| --- | --- |
| Deliver | The specialist calls `submitDelivery` with the content hash and previous version. The independent signer verifies the finalized submission and client access to the exact bytes. Recording its signature with `attestAccess` starts the agreed review window at chain time. |
| Review | The buyer uses `acceptDelivery` for that version or `requestCorrection` with a reason commitment within the review window and agreed correction limit. Each new recorded access receipt starts a new window. `viewDelivery` retains earlier versions and corrections. |
| Amend | The specialist proposes an invoice using `proposeChange`. The buyer approves its exact digest and surcharge with `approveChange`. Approval replans the remaining effort and increments the agreement version. Previously elapsed allocations remain historical. |
| Settle directly | Either party proposes a split with `proposeDirectSettlement`. The other can accept the digest. A change in the work state supersedes the offer. |
| Dispute | Either party can call `openWorkDispute` for the active agreement, identifying the disputed clause, evidence, delivery version and capped compensation. Only the specialist can open a silence claim after the review window expires. The audit contract handles replies, reviews and the verdict. |
| Apply the outcome | Either owner can endorse a split with `agreeWorkSettlement`. Anyone can apply a matching settlement or final verdict. A Yes awards principal and claimed compensation to the claimant. A No awards principal to the respondent. On a silence-only claim, the client can still accept the exact delivery before an audit decision or settlement finalizes. |
| Withdraw | Closing the work credits principal, applicable compensation, earned fees and unused deposits. Each recipient reads `viewClaimable` or `viewClaimBalance` and signs `withdraw` for their own credit. |

On a verdict the losing party covers actual reports from its deposit. On a compromise or late acceptance the parties split incurred fees equally, with the specialist paying an odd micro-CCD. If the fallback window ends without a ruling, the booking stays funded. The parties may agree a settlement or jointly appoint another auditor within their remaining fee budget.

## Deployment and compatibility

Initialize the audit instance first. Marketplace initialization pins the genesis hash, verifier public key, audit instance address and audit module reference. Each deployed instance owns its state and escrow.

The older `submitAuditableRequest` entry point commits to an audit policy and allows a confirmed booking to open independent advisory questions through `openAuditCase`. Those verdicts leave its reserves in escrow. The plain `submitRequest` entry point records the supplied policy commitment. A compatible instance can recover the delivery lifecycle through `enableCommittedWork` only if the original terms already committed to that exact work policy. For new paid work use `submitWorkRequest`, which initializes delivery, financial disputes and withdrawals as part of funding.
