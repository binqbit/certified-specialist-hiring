# Development

Run commands from the repository root. The contract test environment creates fresh accounts and contracts for each scenario. [Demo quick start](../README.md#run-the-demo) · [Deployment and recovery](backend-operations.md)

## Repository map

| Area | Owns |
| --- | --- |
| [Web workspace](../apps/web) | Directory, account and qualification views, negotiations, booking, work and audit screens. Feature directories contain their own presentation. The app shell owns navigation and shared styling. |
| [Backend](../apps/backend) | The API, worker and SQL migrations. `identity` owns sessions. `market` owns briefs, offers, matching, evidence and internal agents. `booking` owns wallet attempts, the finalized index, work materials and signer jobs. `chain` connects to the verifier. |
| [Marketplace contract](../contracts/marketplace/README.md) | Qualification policies, profiles, capacity, bookings, work commitments, escrow and withdrawals. |
| [Audit contract](../contracts/audit/README.md) | Auditor terms, published lists, panel quotes, case rounds, votes and verdicts. |
| [Audit interface](../crates/auditor-interface) | Types shared by the audit contract and consumers of its quotes and decisions. |
| [Marketplace chain library](../crates/marketplace-chain) | Finalized deployment reads, common booking and credential checks, advisory qualification catalogue. Used by the backend and verifier. |
| [Web3 ID verifier](../services/web3id-verifier/README.md) | The service that validates wallet presentations and signs booking authorizations. |
| [Booking wallet](../packages/booking-wallet/README.md) | Shared transaction encoding and checks, plus a standalone booking confirmation client. |
| [Backend infrastructure](../infra/backend) | Compose images, managed startup and recovery, database roles and monitoring. |
| [Integration tests](../tests) | Disposable service and browser scenarios and shared fixtures. Contract and verifier integration tests live with their respective crates. |

Keep a change with the component that owns the decision. For database changes, add a migration and preserve the checksums of applied migrations. When a contract interface changes, check the consumer and wallet encodings against the generated schemas. The hosted workflows use the committed dependency locks and the repository's Rust toolchain.

## Work on the web interface

Start the local demo, then install the web dependencies and start the development server with Node.js 22.12+ or 24.

```sh
npm --prefix apps/web ci
npm --prefix apps/web run dev
```

Open the URL printed by Vite. Its `/api` proxy defaults to port 8080. Set `CSH_DEV_API_ORIGIN` in the shell for a different backend port. Run `npm --prefix apps/web run build` to type-check and build the release assets. After editing the local booking-wallet package, rerun `npm --prefix apps/web ci` to refresh the web app's installed copy.

## Run the backend and browser checks

| CI job | What it exercises |
| --- | --- |
| `backend` | Formatting, all-target Clippy, ordinary backend tests, isolated PostgreSQL integration and dependency readiness. |
| `workspace` | Compose profile checks, database migrations, monitoring, managed updates, authenticated browser journeys, production restart and private delivery recovery. Each scenario uses separate projects and volumes. |
| `test` | Offline Wasm execution, Web3 ID proofs, wallet compatibility and settlement with private delivery. The command is in the next section. |

For the native backend, use the toolchain in `rust-toolchain.toml` and a local PostgreSQL installation with its server utilities. The database checks initialize a temporary cluster under the current unprivileged user.

```sh
rustup component add rustfmt clippy
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked -p backend
python3 tests/backend/wallet_sessions.py
```

For the `workspace` job, use Python 3.11+, Node.js 24 and Docker Compose with daemon access. The delivery checks also require OpenSSL with Ed25519 support and gzip. The browser suite runs against a disposable demo that the test script starts. Add `--with-deps` to the Chromium installation command on Ubuntu if the browser's system dependencies are missing, as GitHub Actions does.

```sh
python3 tests/backend/compose_modes.py
npm --prefix tests/e2e ci --no-audit --no-fund
(cd tests/e2e && npx --no-install playwright install --only-shell chromium)
python3 tests/backend/check.py --browser
python3 tests/backend/compose_production.py
python3 tests/backend/compose_delivery.py
```

`CSH_CHROMIUM_PATH` selects an existing Chromium executable in place of the Playwright download. To run one spec directly, point `CSH_WEB_BASE_URL` at a **disposable demo** and use `npm --prefix tests/e2e test -- specs/agent-turns.spec.js`. The suite creates sample records. Run `python3 tests/backend/check.py` for the deployment and database smoke checks alone. [Workspace workflow](../.github/workflows/backend.yml)

## Run the contract suite

With Docker Engine and the Compose plugin, or Docker Desktop in Linux container mode, run the same build and test steps as the contract workflow.

```sh
docker compose -f compose.yaml build test &&
  docker compose -f compose.yaml up --no-build --pull never --exit-code-from test test
```

The build downloads pinned dependencies and compiles the marketplace and audit modules. The test container runs with external networking disabled. It exercises the issuer registry, proofs for synthetic credentials, the wallet SDK, private file access, both normal and disputed bookings, and final withdrawals. The suite works without a wallet or a Concordium node. [Contract workflow](../.github/workflows/contract-tests.yml) · [Public Testnet acceptance](workspace.md#public-testnet-acceptance)

After source edits, run both commands again. Use only the second command to replay an existing image offline. When finished, run `docker compose -f compose.yaml down`. To keep the compiled marketplace module and schema, copy them from the stopped test container first.

```sh
mkdir -p target/concordium
docker compose -f compose.yaml cp test:/workspace/target/concordium/marketplace.wasm.v1 target/concordium/
docker compose -f compose.yaml cp test:/workspace/target/concordium/marketplace.schema.bin target/concordium/
docker compose -f compose.yaml down
```

The audit outputs in the same container directory are `audit.wasm.v1` and `audit.schema.bin`. Pin the module reference of the artifact you actually deploy. [Build the contracts natively](../contracts/marketplace/README.md#build-and-test-locally) · [Verify the upstream issuer fixture](../tests/fixtures/cis4/README.md#verify-the-fixture)
