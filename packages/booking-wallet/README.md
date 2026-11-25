# Booking wallet

The marketplace web app imports the booking and funding adapters from `src/`. The standalone verifier page in `verifier/` uses the same booking adapter. Tests compare transaction parameters against the compiled contract schemas.

## Verify a qualification in the Concordium Wallet for Web

Build the marketplace and audit Wasm modules and their schemas first. The wallet tests compare each supported entrypoint with its compiled schema. The browser build extracts the `marketplace.confirmRequest` parameter schema from `target/concordium/marketplace.schema.bin`. Use this client with the corresponding module. Install Node.js 24 and run the following commands in this directory. [Contract build instructions](../../contracts/marketplace/README.md)

```sh
npm ci
npm test
npm run build
npm run dev
```

Open the local URL printed by Vite in a browser with Concordium Wallet for Web. The development server proxies `/v1` to the verifier on `http://127.0.0.1:8080`. To serve the page from the Rust process, set `CSH_WALLET_DIST` to the absolute path of the generated `dist/` directory when starting the verifier. Serve the page and verifier API from the same origin over HTTPS when deployed. Use synthetic testnet accounts and a pending request funded by a buyer who selected the exact published issuer and qualification policy in `Terms.qualification`. Anyone can publish a registry-backed policy after launch. Compare the issuer address and key with the centre’s authenticated records when selecting it. [Issuer onboarding and example certifications](../../docs/web3-id-credentials.md)

1. Enter a booking request ID. Review the parties, work price, time, delivery deadline and specialist deposit, along with the network, marketplace, registry, qualification and terms digest.
2. Choose **Prove qualification in Wallet**. Select the specialist's account on the matching network and approve the three requested fields. The wallet produces an original Web3 ID presentation bound to the server's challenge. The page sends it directly to the verifier.
3. Choose **Confirm booking and deposit**. The client decodes the verifier's bytes using the compiled contract schema, matches the booking, expiry and terms, and simulates the call through the wallet's node. Review and approve the transaction in the wallet. This client submits ordinary capacity with an empty overtime list. The contract enforces the credential and capacity checks again.
4. The page shows the submitted transaction hash and waits for the finalized result. If the connection drops after submission, use that hash to inspect the outcome before trying again.

The adapter tests exercise the wallet request shape, account and network checks and contract parameter encoding. They run without an extension. A wallet consent and finalized testnet transaction require a connected holder with an issued credential. [Official wallet API](https://docs.concordium.com/en/mainnet/tutorials/using-ID-in-dApps/wallet-connectors-tutorial.html)

After installing the wallet dependencies, run the following interoperability test from the repository root. The Node process uses the wallet client's attribute statements and the official JS SDK prover with a fresh synthetic credential. The Rust verifier checks the resulting presentation bytes, issuer signature, holder proof and booking policy.

```sh
cargo test --locked -p web3id-verifier --test proof -- --include-ignored
```
