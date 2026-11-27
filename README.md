# Certified Specialist Hiring

Certified connects clients with specialists for fixed-price work. A client can compare qualifications and portfolio evidence, share a private brief and negotiate with a specialist. Each party can delegate part of that conversation to an agent. Both approve the terms. On a configured Concordium Testnet deployment, their wallets fund the booking, prove the required qualification and settle payment after delivery or independent review.

## Run the demo

From the repository root, with Docker Compose and Python 3.11 or later installed, run the following command.

```sh
./infra/backend/manage up
```

Open the [local directory](http://127.0.0.1:8080), sign in as **Maya Chen** and share a brief for **CSV data quality review**. Open a separate browser profile as **Olena Kovalenko** to reply with a quote. The demo uses sample accounts, persists your changes and works without a wallet or an AI key. [Workspace walkthrough](docs/workspace.md)

## Documentation

- [How hiring works](docs/how-it-works.md) follows a job from search through delivery, payment and disputes.
- [Architecture](docs/architecture.md) explains who can make each decision and how the services and contracts interact.
- [Development](docs/development.md) maps the repository and shows how to run the backend, browser and offline contract tests.
- [Deployment and recovery](docs/backend-operations.md) covers production configuration, monitoring, updates and backups.
- [All guides](docs/README.md) includes agent setup, qualifications and service interfaces.
