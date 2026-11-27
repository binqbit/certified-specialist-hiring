# Web3 ID booking verifier

The verifier checks a specialist’s original Web3 ID presentation for one pending booking and signs a short-lived confirmation authorization. Its signing key is pinned in the marketplace contract. The specialist approves the payable transaction in their own wallet. [Marketplace credential checks](../../contracts/marketplace/README.md#credential-verification)

## Local verification

The offline Compose suite generates real holder proofs from synthetic credentials, checks JavaScript and Rust interoperability, submits the authorization to the compiled marketplace and exercises a revocation in the compiled CIS-4 registry. The proof uses finalized booking data supplied by a local reader. For a wallet extension and public node, use the separate Testnet procedure. [Run the contract suite](../../docs/development.md#run-the-contract-suite) · [Public Testnet acceptance](../../docs/workspace.md#public-testnet-acceptance)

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

Start with `cargo run --locked -p web3id-verifier`. With the wallet bundle enabled, open the service URL in a browser with Concordium Wallet for Web. For a remote site, serve the verifier and wallet behind one HTTPS origin. The service keeps pending challenges in memory for up to five minutes. Restarting the service invalidates outstanding challenges. Run a single instance for this flow. [Wallet instructions](../../packages/booking-wallet/README.md) · [Concordium node endpoints](https://docs.concordium.com/en/mainnet/technical-reference/concordium-client/transactions.html)

## Request and confirmation

1. `POST /v1/challenges` with `{"requestId":"<32-byte hex>"}`. The service reads the deployment, pending booking, issuer policy and cryptographic parameters at a finalized block. It checks the genesis hash, module references, issuer key, schema hash, credential type and verifier key. The response includes a fresh challenge, booking terms digest, exact deposit, issuer registry, required qualification and expiry.
2. With the holder's consent, the wallet calls `requestVerifiablePresentation` with the challenge and exactly three reveal statements for the selected registry. The two account fragments fit Web3 ID's 31-byte string limit. The verifier rejects an unexpected account, award, type, issuer, network, challenge or statement, and checks the cryptographic proof against the chain parameters and issuer key.
3. `POST /v1/presentations` with `{"challenge":"<32-byte hex>","presentation":{...}}`. Each challenge can be used once. The verifier rereads finalized booking state, checks the holder entry and status at that block, and returns the serialized `ConfirmRequest` under `parameter`, the signed expiry, request ID, terms digest and specialist deposit. If proof verification consumes the challenge and fails, request a fresh one.
4. The wallet previews the call and asks the specialist to sign. The marketplace independently checks the signed request and its nonce, live issuer and schema, active credential, hours and deposit before recording confirmation. A stale approval after revocation fails without reserving the specialist's funds or hours. [Issuer registry standard](https://proposals.concordium.com/CIS/cis-4.html)

`GET /v1/ready` reads the pinned marketplace at a recent finalized block and checks the verifier’s loaded public key against the contract. Its response contains the network genesis hash, marketplace address and module reference. The backend checks these values before marking the verifier ready.

## Qualifications for discovery

`GET /v1/recommendations` returns the marketplace's published advisory list for each specialty with the issuer, programme, rationale and official verification resource. `GET /v1/specialists/{account}/qualifications` returns that account's self-declared profile, its revision and the finalized block. A Web3 ID entry identifies its registry, key, schema, code and exact policy ID. The `registryEvidence` field reports whether those pins still match at the same finalized block and returns class-level metadata references on a match. An issuer lookup failure is reported as unknown for that listing. An external entry carries an issuer name, award title and verification link supplied by the specialist. The API returns the link as data. The agent can compare it with an independently sourced verification resource. `recommendedFor` lists a specialty only for an explicitly attributed genesis hash and policy ID. Holder verification takes place during the booking-specific proof. [Default recommendations, independent credentials and provenance](../../docs/web3-id-credentials.md)
