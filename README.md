# Certified Specialist Hiring

Certified connects clients with specialists for fixed-price work. A client can compare qualifications and portfolio evidence, share a private brief and negotiate with a specialist. Each party can delegate part of that conversation to an agent. Both approve the terms. On a configured Concordium Testnet deployment, their wallets fund the booking, prove the required qualification and settle payment after delivery or independent review.

## Run the demo

Use Linux, macOS or WSL 2 with Python 3.11+, `curl` and a running Docker Engine with the Compose plugin. Docker Desktop works in Linux container mode. Run Docker commands as a user with access to the daemon.

From the repository root, run the following commands. The defaults work without an `.env` file. The first start downloads dependencies, builds the images and generates local database credentials.

```sh
./infra/backend/manage up && curl -fsS http://127.0.0.1:8080/readyz
```

Open the [marketplace](http://127.0.0.1:8080) and select **Sign in → Maya Chen**. Create a brief and share it on **CSV data quality review**. In a separate browser profile, sign in as **Olena Kovalenko**, open the proposal and send a quote. Back as Maya, refresh the proposal and approve it. Both participants can then see **Agreed terms**. The demo uses sample accounts and works without a wallet or an AI key. [Example brief and quote](docs/workspace.md#try-the-local-journey)

The demo starts the website and API, background worker, PostgreSQL and [Prometheus](http://127.0.0.1:9090). If startup fails, inspect the service status and logs.

```sh
docker compose -f compose.backend.yaml ps -a
docker compose -f compose.backend.yaml logs --tail=100 bootstrap migrate api worker
```

Stop the demo with `docker compose -f compose.backend.yaml down`. Run `./infra/backend/manage up` again to resume with the same database and credentials. To change ports or enable optional integrations, copy `.env.example` to `.env` and edit the settings before starting.

## Start other service configurations

| Configuration | Start from the repository root | Default marketplace |
| --- | --- | --- |
| Demo with private object storage | `./infra/backend/manage --delivery up` | `http://127.0.0.1:8080` |
| Production configuration with sample accounts disabled | `./infra/backend/manage --production up` | `http://127.0.0.1:18080` |
| Production configuration with private object storage | `./infra/backend/manage --production --delivery up` | `http://127.0.0.1:18080` |

Private storage setup requires OpenSSL with Ed25519 support. Public Testnet booking requires a configured node, marketplace contracts, Web3 ID verifier and delivery signer. Production uses its own database, credentials and Prometheus on port `19090`. [Configuration, stopping and recovery](docs/backend-operations.md) · [Verifier setup](services/web3id-verifier/README.md)

## Run the tests

The offline contract suite runs the Web3 ID, wallet, private delivery and settlement scenarios with local fixtures. It builds the test image on the first run and executes without external networking.

```sh
docker compose -f compose.yaml up --build --exit-code-from test test
```

Remove the stopped test container with `docker compose -f compose.yaml down`.

For the remaining GitHub Actions checks, follow the commands for Rust lint and tests, isolated PostgreSQL integration, browser flows and Compose deployment and recovery. [Run the CI checks locally](docs/development.md#run-the-backend-and-browser-checks)

## Documentation

- [How hiring works](docs/how-it-works.md) follows a job from search through delivery, payment and disputes.
- [Architecture](docs/architecture.md) explains who can make each decision and how the services and contracts interact.
- [Development](docs/development.md) maps the repository and shows how to run the web development server.
- [Deployment and recovery](docs/backend-operations.md) covers production configuration, monitoring, updates and backups.
- [All guides](docs/README.md) includes agent setup, qualifications and service interfaces.
