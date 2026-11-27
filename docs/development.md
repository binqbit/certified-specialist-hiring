# Development

Run commands from the repository root. For the first local marketplace start, follow the [demo quick start](../README.md#run-the-demo). For a persistent wallet deployment, use the [operations guide](backend-operations.md). The contract test environment creates fresh accounts and contracts for each scenario.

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
| `backend` | Formatting, all-target Clippy, ordinary backend tests, database integration and dependency readiness. |
| `workspace` | Compose configuration, authenticated HTTP and browser journeys, production restart, monitoring, managed update, backup and recovery. Each scenario starts its own projects and volumes. |
| `test` | Offline Wasm execution, Web3 ID proofs, wallet compatibility and settlement with private delivery. |

For the native backend, use the toolchain in `rust-toolchain.toml` and a local PostgreSQL installation with its server utilities. The database checks initialize a temporary cluster under the current unprivileged user.

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked -p backend
python3 tests/backend/wallet_sessions.py
```

For an end-to-end browser run, install Chromium once and run the suite with Docker Compose available. On a Linux host missing browser system libraries, Playwright's `install --with-deps --only-shell chromium` command installs them too.

```sh
npm --prefix tests/e2e ci
(cd tests/e2e && npx --no-install playwright install --only-shell chromium)
python3 tests/backend/check.py --browser
```

For a single spec, point `CSH_WEB_BASE_URL` at a **disposable demo** and run `npm --prefix tests/e2e test -- specs/agent-turns.spec.js`. These tests write sample records. `CSH_CHROMIUM_PATH` selects an existing Chromium executable. The remaining Compose checks run with `python3 tests/backend/compose_modes.py`, `python3 tests/backend/compose_production.py` and `python3 tests/backend/compose_delivery.py`.

## Run the contract suite

With Docker Engine and the Compose plugin, or Docker Desktop in Linux container mode, run the following command.

```sh
docker compose up --build --exit-code-from test test
```

The build downloads pinned dependencies and compiles the marketplace and audit modules. The test container runs with external networking disabled. It exercises the issuer registry, an actual credential proof, private file access, both normal and disputed bookings, and final withdrawals. Neither a wallet nor a node is required for this suite. For the separate live exercise, see [public Testnet acceptance](workspace.md#public-testnet-acceptance).

Run the same command after source edits. To replay an already built image offline, use `docker compose up --no-build --pull never --exit-code-from test test`. To copy the marketplace module and schema from the stopped test container before removing it, use the commands below.

```sh
mkdir -p target/concordium
docker compose cp test:/workspace/target/concordium/marketplace.wasm.v1 target/concordium/
docker compose cp test:/workspace/target/concordium/marketplace.schema.bin target/concordium/
docker compose down
```

The audit outputs in the same container directory are `audit.wasm.v1` and `audit.schema.bin`. Pin the module reference of the artifact you actually deploy. [Build the contracts natively](../contracts/marketplace/README.md#build-and-test-locally) · [Verify the upstream issuer fixture](../tests/fixtures/cis4/README.md#verify-the-fixture)
