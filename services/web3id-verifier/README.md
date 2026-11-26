# Web3 ID booking verifier

The specialist proves an issuer-backed professional qualification for one pending booking. The Rust service verifies an original Web3 ID presentation using Concordium Rust SDK 10.0.0. Its Ed25519 signing key authorizes only the marketplace confirmation format. The specialist separately approves the payable transaction with the account named in the booking. [Contract ABI](../../contracts/marketplace/README.md#credential-verification) · [Concordium proof protocol](https://docs.concordium.com/en/mainnet/how-to/web3-id/create-proofs.html)

The backend and verifier share the finalized Concordium reader and qualification catalogue. The verifier service owns the challenge lifecycle, proof verification and signing key. [Chain reader](../../crates/marketplace-chain/src/chain) · [Proof verification](src/proof.rs)

## Local verification

The [Docker Compose test environment](../../README.md#run-the-local-contract-environment) runs the full suite from a clean checkout, including JavaScript-to-Rust proof verification.

Build the marketplace and auditor Wasm modules first using the [workspace build instructions](../../contracts/marketplace/README.md#build-and-test-locally). From the repository root run:

```sh
cargo test --locked --workspace
cd packages/booking-wallet
npm ci
npm test
npm run build
cd ../..
cargo test --locked -p web3id-verifier --test proof -- --include-ignored
node --test crates/marketplace-chain/catalog/recommendations.test.mjs
```

The tests issue synthetic commitments, generate cryptographic presentations with the holder key and verify the issuer signature and holder proof. An HTTP integration test exchanges a challenge for encoded confirmation bytes and submits those bytes to the local Concordium Wasm engine. It supplies finalized data through a local test reader. A separate test uses two funded requests and a compiled CIS-4 registry to exercise revocation after proof verification. The proof contains only the qualification code and the two issuer-signed fragments of the specialist account. Public confirmation includes the holder key, which can link bookings involving the same credential.

## Run the wallet and verifier against a node

Configure a marketplace initialized with the verifier public key. Publish at least one CIS-4 policy. The buyer selects its exact ID in the funded request. The specialist needs a pending booking and a compatible credential from that issuer. Issuance, account binding, expiry and revocation belong to the certification centre. [Issuer setup and schema](../../docs/web3-id-credentials.md)

| Setting | Value |
| --- | --- |
| `CSH_NETWORK` | Use `testnet` for the integration rehearsal. The SDK supplies the expected genesis hash. |
| `CSH_NODE_URL` | Node gRPC v2 URL, e.g. `https://grpc.testnet.concordium.com:20000`. Remote nodes require TLS. A local node can use HTTP on loopback. |
| `CSH_MARKET_INDEX`, `CSH_MARKET_SUBINDEX` | Decimal instance index and subindex of the selected marketplace. |
| `CSH_MARKET_MODULE` | The 32-byte hex module reference from this marketplace deployment. |
| `CSH_VERIFIER_KEY_FILE` | Path to a protected file holding the verifier's 32-byte Ed25519 seed in hex, corresponding to the key pinned in the contract. This role requires no CCD spending key. |
| `CSH_WALLET_DIST` | Optional path to the built `packages/booking-wallet/dist` to serve the wallet from the same origin. |
| `CSH_LISTEN` | Defaults to `127.0.0.1:8080`. |

Start with `cargo run --locked -p web3id-verifier`. With the wallet bundle enabled, open the service URL in the Concordium Wallet for Web browser. For a remote site, serve the verifier and wallet behind one HTTPS origin. The service keeps pending challenges in memory for up to five minutes. Restarting the service invalidates outstanding challenges. Run a single instance for this flow. [Wallet instructions](../../packages/booking-wallet/README.md) · [Concordium node endpoints](https://docs.concordium.com/en/mainnet/technical-reference/concordium-client/transactions.html)

## Request and confirmation

1. `POST /v1/challenges` with `{"requestId":"<32-byte hex>"}`. The service reads the deployment, pending booking, issuer policy and cryptographic parameters at a finalized block. It checks the genesis hash, module references, issuer key, schema hash, credential type and verifier key. The response includes a fresh challenge, booking terms digest, exact deposit, issuer registry, required qualification and expiry.
2. With the holder's consent, the wallet calls `requestVerifiablePresentation` with the challenge and exactly three reveal statements for the selected registry. The two account fragments fit Web3 ID's 31-byte string limit. The verifier rejects an unexpected account, award, type, issuer, network, challenge or statement, and checks the cryptographic proof against the chain parameters and issuer key.
3. `POST /v1/presentations` with `{"challenge":"<32-byte hex>","presentation":{...}}`. Each challenge can be used once. The verifier rereads finalized booking state, checks the holder entry and status at that block, and returns the serialized `ConfirmRequest` under `parameter`, the signed expiry, request ID, terms digest and specialist deposit. A fresh challenge is required after a failed verification attempt.
4. The wallet previews the call and asks the specialist to sign. The marketplace independently checks the signed request and its nonce, live issuer and schema, active credential, hours and deposit before recording confirmation. A stale approval after revocation fails without reserving the specialist's funds or hours. [Issuer registry standard](https://proposals.concordium.com/CIS/cis-4.html)


`GET /v1/ready` reads the pinned marketplace at a recent finalized block and checks the verifier’s loaded public key against the contract. Its response contains the network genesis hash, marketplace address and module reference. The backend checks these values before marking the verifier ready.

## Qualifications for discovery

`GET /v1/recommendations` returns the marketplace's published advisory list for each specialty with the issuer, programme, rationale and official verification resource. `GET /v1/specialists/{account}/qualifications` returns that account's self-declared profile, its revision and the finalized block. A Web3 ID entry identifies its registry, key, schema, code and exact policy ID. The `registryEvidence` field reports whether those pins still match at the same finalized block and returns class-level metadata references on a match. An issuer lookup failure is reported as unknown for that listing. An external entry carries an issuer name, award title and verification link supplied by the specialist. The API returns the link as data. The agent can compare it with an independently sourced verification resource. `recommendedFor` lists a specialty only for an explicitly attributed genesis hash and policy ID. Holder verification takes place during the booking-specific proof. [Default recommendations, independent credentials and provenance](../../docs/web3-id-credentials.md)
