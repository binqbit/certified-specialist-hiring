# Certified Specialist Hiring

Certified Specialist Hiring is a marketplace for hiring qualified specialists through agents. A client can draft a brief, compare specialists and negotiate with the specialist’s agent. Each owner controls their negotiation limits and approves the final version. Concordium Web3 ID verifies the required qualification when booking.

The [architecture map](docs/architecture.md#repository-map) identifies the owner of each contract, API operation, agent workflow and finalized booking observation.

## Run the marketplace workspace

To enable OpenAI assistance, copy `.env.example` to `.env` and set `OPENAI_API_KEY`. The worker uses `OPENAI_MODEL=gpt-6-luna` by default. Manual matching and negotiation also work without a key. [Using the internal agents](docs/agent-integration.md)

From the repository root, start the demo with Docker Compose and Python 3.11+ on Linux, macOS or WSL. The helper creates credentials on the first run and reuses the project’s database on later runs.

```sh
./infra/backend/manage up
curl --fail http://127.0.0.1:8080/readyz
```

Open the [specialist directory](http://127.0.0.1:8080). The Rust API serves the React application and stores offers, private briefs and shared proposals in PostgreSQL. In the local profile, select **Sign in → Maya Chen**, open **CSV data quality review** and share a brief with Olena Kovalenko. Open a separate browser profile as Olena to quote, then review the same version as Maya. Local accounts and listings are synthetic. The [workspace guide](docs/workspace.md) covers the user flows, API, and Testnet wallet configuration.

Start a separate production deployment on the same host with the following command.

```sh
./infra/backend/manage --production up
curl --fail http://127.0.0.1:18080/readyz
```

The [production catalogue](http://127.0.0.1:18080) starts with its own database and credentials, with synthetic accounts disabled. To enable wallet sign-in, configure the Testnet node and public origin in `.env.production`. For an internet-facing deployment, route your HTTPS origin to the API’s loopback port. Prometheus is available locally on port 9090 for the demo and 19090 for production. [Deployment settings and managed updates](docs/backend-operations.md#choose-a-deployment)

Add `--delivery` to either command to start the private file store. The independent access signer starts when the deployment pins are configured. [Delivery setup, backup and restore](docs/backend-operations.md#private-delivery)

## Run the local contract environment

From a clean checkout, run this command with Docker Engine and the Compose plugin (or Docker Desktop in Linux container mode).

```sh
docker compose up --build --exit-code-from test test
```

The first build downloads the pinned toolchains, private storage binary and locked dependencies. It compiles the marketplace and audit Wasm modules and their ABI schemas, verifies the checksum of the upstream CIS-4 registry, and builds the wallet client against the generated marketplace schema. The test container then runs with external networking disabled. A temporary SeaweedFS store on its own loopback interface exercises private delivery, disputed work and final withdrawals. It needs no wallet, keys, RPC endpoint or host Rust and Node.js installations.

Look for `local_credential_booking_and_audit ... ok` in the Rust results. This scenario verifies an issuer-backed Web3 ID proof, funds and confirms a booking, sends the dispute through both audit rounds, and reads the verdict from the audit contract. That scenario exercises the original auditable booking interface. The work lifecycle suite covers signed access receipts, corrections, bilateral amendments, governed disputes, replacement, settlement credits and withdrawal against the compiled Wasm. Other tests cover revocation before confirmation, rollback, and interoperability between the JavaScript prover and Rust verifier. The command exits with the test result after the wallet adapter and certification catalogue checks finish.

Run the same command again to test edits. To replay the existing image offline, run `docker compose up --no-build --pull never --exit-code-from test test`. Each contract scenario initializes fresh accounts, balances and contract instances in Concordium’s local Wasm engine. The public Testnet exercise uses Browser Wallet and a credential that the test issuer can revoke. [Public Testnet acceptance](docs/workspace.md#public-testnet-acceptance) · [Concordium integration testing](https://docs.concordium.com/en/mainnet/how-to/smart-contracts/integration-test-contract.html)

The stopped container retains the build outputs. For example, to copy the marketplace module and schema into the checkout, then remove the test container, run the following commands.

```sh
mkdir -p target/concordium
docker compose cp test:/workspace/target/concordium/marketplace.wasm.v1 target/concordium/
docker compose cp test:/workspace/target/concordium/marketplace.schema.bin target/concordium/
docker compose down
```

The audit module and schema are in the same directory as `audit.wasm.v1` and `audit.schema.bin`. Use the module reference from the exact artifact you deploy. A native build under a different Cargo home can embed different dependency paths and produce a different module hash with the same ABI. The CIS-4 fixture includes its own procedure for rebuilding the pinned upstream bytes. [Rebuild the credential registry](tests/fixtures/cis4/README.md#verify-the-fixture)

## Docs

- [Concept](docs/concept.md): the problem, the people involved, and the role of Concordium.
- [How It Works](docs/how-it-works.md): from the first request to delivery, payment, and dispute resolution.
- [Architecture](docs/architecture.md): how the agents, smart contract, and private services work together.
- [Internal negotiation API](docs/agent-integration.md) covers evidence-based shortlisting, private recommendations for each party, shared questions and replies, and scoped negotiation.
- [Booking contract](contracts/marketplace/README.md) covers the Concordium ABI and local integration tests.
- [Audit contract](contracts/audit/README.md) covers registration, panels, signed reviewer reports, repeat review and final verdicts for consuming contracts.
- [Web3 ID verifier](services/web3id-verifier/README.md) explains the proof, wallet flow and local cryptographic tests.
- [Professional qualifications](docs/web3-id-credentials.md) gives existing certification examples and instructions for centres issuing Web3 ID credentials.
- [Documentation index](docs/README.md)
