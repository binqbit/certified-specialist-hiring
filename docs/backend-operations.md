# Local backend operations

The base backend runs an API and a worker from one Rust crate. The optional private delivery profile runs an additional signing worker. The API serves the browser workspace, marketplace API, health checks and metrics over HTTP. The worker records a heartbeat in PostgreSQL so an operator can verify it still has write access. The worker and API share the same release image and embedded migration history. Booking and dispute state remains in the contracts. [Start the backend](../README.md#run-the-marketplace-workspace)

## Services and data

| Service | Responsibility |
| --- | --- |
| `postgres` | PostgreSQL 18 uses the project’s `pgdata` volume. Only the Compose network exposes the database. |
| `bootstrap` | With the local administrator credential, creates the migration and application roles and grants database access. Repeated execution preserves existing role passwords. |
| `migrate` | Runs `api migrate` as `csh_migrator`. SQLx takes a PostgreSQL advisory lock, runs pending migrations and records their checksums. A failed job blocks startup of the API and worker. |
| `api` | Serves the web bundle at `/`, product routes at `/api`, and `/livez`, `/readyz`, `/metrics` on loopback port 8080. |
| `worker` | Runs an independent dependency check, updates the singleton heartbeat row and exposes the same endpoints inside Compose. |
| `prometheus` | Scrapes both processes every 10 seconds. Its query and alert interfaces listen on loopback port 9090. A separate volume retains samples for seven days or until the configured 512 MB block retention limit is reached. |

`infra/backend/manage init` creates three random credentials under `.local/backend/secrets/`. Rerunning it preserves the secrets. The enclosing directory is private to the host user. The individual file mounts are readable by the non-root container identities. Keep the directory with the retained database volume. Replacing a file alone does not rotate the PostgreSQL role password.

Set `CSH_API_PORT` and `CSH_PROMETHEUS_PORT` to change host ports. Use `CSH_BACKEND_SECRETS_DIR` for an alternative secrets directory, and `CSH_BACKEND_BACKUP_DIR` for archives. Export these variables in the shell used for both the helper and Compose. The defaults resolve relative to the repository root regardless of the caller's directory when using the helper. `COMPOSE_PROJECT_NAME` selects a distinct set of volumes and containers. The default is `certified-hiring-backend`.

## Check service health

```sh
docker compose -f compose.backend.yaml ps -a
docker compose -f compose.backend.yaml logs --tail=100 bootstrap migrate api worker
curl --fail http://127.0.0.1:8080/readyz
curl --fail http://127.0.0.1:8080/metrics
```

The one-shot jobs should show exit code zero. A live HTTP process returns 200 at `/livez`. Each service probes the database every five seconds with a two-second deadline. A missing, changed or newer migration, a failed probe, or a result older than 15 seconds makes `/readyz` return 503. Worker readiness also requires a successful heartbeat write. During an outage, the operational endpoints remain available and readiness recovers after a successful probe.

Wallet sign-in also checks the configured Testnet node and the age of its finalized head. A deployment with pinned contracts checks the marketplace and audit modules at the same block. The API verifies the signing service’s `/v1/ready` response against its own deployment. Work-enabled deployments also require private storage and the delivery signer. The API conditionally creates and reads one fixed, non-sensitive readiness object under `work/_readiness/v1`. The signer uses its own credential to read that object and checks its pinned chain before reporting its deployment and public key to PostgreSQL. A heartbeat older than 75 seconds or from before the current database startup is unavailable. Local delivery without a wallet deployment checks the storage and database.

For a configured integration, `/readyz` includes a `dependencies` object. A failed required check returns 503. The checks run in parallel with a six-second limit for each remote service. Inspect `csh_backend_dependency_ready` by job and dependency. `BackendDependencyUnavailable` identifies which dependency has failed for a minute. The ordinary worker can continue private tasks during a chain outage.

In Prometheus, inspect `up` for scrape reachability and `csh_backend_ready` for dependency health. `csh_worker_heartbeat_last_success_timestamp_seconds` shows the last successful heartbeat in this process. `BackendUnavailable` fires after a target stays unreachable or unready for one minute. Inspect firing alerts in the local Prometheus interface. The Rust services emit JSON logs and honor `RUST_LOG` (default `info`).

Run `python3 tests/backend/check.py` to repeat the CI lifecycle checks locally. It creates two disposable Compose projects on automatically assigned ports, exercises database outages, alert firing and recovery, failed updates and a restore, and removes its own volumes on exit. It also exercises account changes, private data access, concurrent proposals and safe retries. Pass `--browser` after installing the [browser test dependencies](workspace.md#verification) to exercise the UI against the restored database.

## Update the running backend

Check out the desired revision and run the update from the same project and secrets configuration as the existing stack.

```sh
./infra/backend/manage update
```

The helper builds the new images while the current services run and verifies all three credentials over TCP. It pauses the writers, takes a PostgreSQL archive, checks its table of contents, and then runs bootstrap and migrations before starting the new binaries. The command succeeds when all long-running services are healthy. If the pause or backup fails, the helper restarts the application processes that were running before the update. After a migration or startup failure, keep the database and archive, inspect the failed service logs, and deploy a corrected revision. A previous binary can serve a database only if it accepts that database’s migration history.

Add each schema change as a new numbered SQL file under `apps/backend/migrations/`. Keep applied files immutable. Update explicit runtime grants in the migration that introduces a table or column. The migration role owns the schema. The application role can read the migration ledger, update the heartbeat timestamp and access the workspace tables through explicit grants. PostgreSQL major-version upgrades require a separate migration to a fresh volume.

## Back up and restore

`./infra/backend/manage backup` writes a consistent PostgreSQL custom-format archive with ownership, grants, application data and SQLx history. It prints the completed file path. The default directory is `.local/backend/backups/`. Store any backup needed for machine-loss recovery on separate storage. The archive covers the application database. The secrets directory and Prometheus data have separate lifecycles. [PostgreSQL dump format](https://www.postgresql.org/docs/18/app-pgdump.html)

To rehearse recovery, use the source revision appropriate for the archive and a fresh Compose project. The following example creates a separate secrets directory and uses different loopback ports. Run it from the repository root with `DUMP` set to the absolute path of your trusted archive. Run the block in one shell.

```sh
(
  set -eu
  : "${DUMP:?set DUMP to the absolute path of the archive}"
  umask 077
  mkdir -p "$PWD/.local"
  recovery=$(mktemp -d "$PWD/.local/recovery-XXXXXXXX")
  export COMPOSE_PROJECT_NAME="csh-restore-$(basename "$recovery" | tr '[:upper:]' '[:lower:]')"
  export CSH_BACKEND_SECRETS_DIR="$recovery/secrets"
  export CSH_API_PORT=18080 CSH_PROMETHEUS_PORT=19090
  ./infra/backend/manage init
  docker compose -f compose.backend.yaml up --build --wait postgres
  docker compose -f compose.backend.yaml run --rm --no-deps bootstrap
  docker compose -f compose.backend.yaml exec -T postgres \
    pg_restore --single-transaction --exit-on-error -U postgres -d csh < "$DUMP"
  docker compose -f compose.backend.yaml up --build --wait
  curl --fail http://127.0.0.1:18080/readyz
  printf 'Recovery project %s, credentials in %s\n' "$COMPOSE_PROJECT_NAME" "$CSH_BACKEND_SECRETS_DIR"
)
```

Bootstrap creates the PostgreSQL roles before restore. Starting the app after restore lets the migrator validate the restored history and apply any pending migrations. Use `docker compose -f compose.backend.yaml down` with the intended project configuration to stop a stack and retain its volumes. [PostgreSQL restore options](https://www.postgresql.org/docs/18/app-pgrestore.html)

## Private delivery

From the repository root, start the optional private material store together with the backend. Docker Compose, Python 3.11+, OpenSSL and gzip are required for this local profile.

```sh
./infra/backend/manage --delivery up
```

The first run creates two bucket keys, a dedicated PostgreSQL password and an Ed25519 delivery seed in the private `delivery/` subdirectory of the backend secrets directory. It derives `CSH_DELIVERY_PUBLIC_KEY` from the seed on each managed startup. Back up the complete secrets directory separately and restrict access to the backup. Retain the seed for the lifetime of bookings which committed its public key.

The single-node SeaweedFS volume holds the private `csh-delivery` bucket, filer metadata and storage keys. Compose exposes the S3 gateway only on the internal delivery network. Its HTTP rules permit reads and conditional creates beneath `work/`. The underlying filer, master and gRPC interfaces stay on their own network. No storage or signer port is published. The API receives its own writer credential. Only the signer receives the Ed25519 seed, its read-only S3 key and the `csh_delivery` database password. The API can read receipts. The signer can inspect its queue, schedule another check, read the recipient view and insert receipts. The database administrator applies these grants after migration, including when enabling delivery on an existing backend. [SeaweedFS S3 conditional operations](https://github.com/seaweedfs/seaweedfs/wiki/S3-Conditional-Operations)

Without a configured deployment the command starts the local backend and private bucket. To run the signer, set `CSH_TESTNET_NODE`, `CSH_MARKET_INDEX`, `CSH_MARKET_SUBINDEX` and `CSH_MARKET_MODULE` to your verified deployment settings and rerun the command. The helper enables the `signing` Compose profile when the pins are present. In the normal funding flow the buyer and specialist review terms containing the delivery public key. Receipt issuance requires finalized booking and delivery state and a successful full read of the committed bytes. The ordinary background worker has independent credentials and responsibilities.

```sh
docker compose -f compose.backend.yaml -f compose.delivery.yaml --profile signing ps -a
docker compose -f compose.backend.yaml -f compose.delivery.yaml --profile signing logs --tail=100 objects-store objects delivery-grants delivery-signer
./infra/backend/manage --delivery backup
./infra/backend/manage --delivery update
```

The helper also detects an existing delivery volume when running a standard backup or update. During backup it pauses the running application processes and signer, then stops the object store. It saves the PostgreSQL dump, the cold object volume and a checksum manifest as one recovery directory and resumes the previously running services. During update it starts the new release after the checkpoint. The first update from a database-only stack creates a recovery set containing the database alone. Archive data includes private files and storage metadata. Keep it on access-controlled, encrypted storage.

### Recover a delivery-enabled project

Use an unused Compose project, different loopback ports, the matching protected copy of the full secrets directory and a trusted recovery set. Recovery checks the manifest, signing key, both archive hashes and the object archive structure before starting services. It refuses to write into a project with an existing database or object volume. It creates the signing role before restoring database grants, imports the private objects, then runs normal migrations and starts the services. Keep all parts from the same checkpoint.

```sh
export COMPOSE_PROJECT_NAME=csh-delivery-recovery
export CSH_API_PORT=18080 CSH_PROMETHEUS_PORT=19090
export CSH_BACKEND_SECRETS_DIR=/absolute/path/to/recovered/secrets
./infra/backend/manage --delivery restore /absolute/path/to/csh-backup-delivery
curl --fail http://127.0.0.1:18080/readyz
```

### Verify without a Docker daemon

With the SeaweedFS 4.55 `weed` binary, Docker Compose CLI and curl with AWS SigV4 support, run the storage check below. It creates a disposable store and fresh credentials, checks denied anonymous and read-only writes, tests a failed overwrite, and recovers private bytes from a cold backup. `--wasm` also exercises the real Rust storage client against that bucket, signs the downloaded content, starts review on the compiled contracts and checks the final withdrawal. Build the modules with the repository’s local contract workflow before selecting this option. [SeaweedFS 4.55 release](https://github.com/seaweedfs/seaweedfs/releases/tag/4.55)

```sh
python3 tests/backend/delivery_storage.py --weed /absolute/path/to/weed --wasm
```
