# Backend operations

The base backend runs an API and a worker from one Rust crate. The optional private delivery profile runs an additional signing worker. The API serves the browser workspace, marketplace API, health checks and metrics over HTTP. The worker records a heartbeat in PostgreSQL so an operator can verify it still has write access. The worker and API share the same release image and embedded migration history. Booking and dispute state remains in the contracts. [Start the backend](../README.md#run-the-marketplace-workspace)

## Choose a deployment

Run the commands from the repository root with Docker Compose and Python 3.11 or newer.

| Environment | Command | Expected result |
| --- | --- | --- |
| Contract TEST | `docker compose up --build --exit-code-from test test` | Builds the Wasm modules, then runs the offline contract, backend and wallet checks to completion. |
| Local demo | `./infra/backend/manage up` | Directory on `127.0.0.1:8080`, five selectable local accounts, three initial offers and Prometheus on port 9090. |
| Production | `./infra/backend/manage --production up` | Directory on `127.0.0.1:18080`, its own database and credentials, and Prometheus on port 19090. The directory is read-only until wallet sign-in is configured. |
| Private material storage | `./infra/backend/manage --production --delivery up` | Adds the private bucket to production. Use `./infra/backend/manage --delivery up` for the demo. [Private delivery](#private-delivery) |

The demo reads `.env`. Production loads the defaults in `infra/backend/production.env` and overrides from the optional, Git-ignored `.env.production`. Exported shell settings take precedence. The default production project is `certified-hiring-production`, with credentials and archives under `.local/production/`. Use a fresh production project and keep the same settings for later updates and backups. Production startup checks the retained database volume’s mode before using it.

Put the actual `CSH_PUBLIC_ORIGIN` and `CSH_TESTNET_NODE` in `.env.production` to enable Testnet wallet sign-in. To enable booking, also supply the deployed marketplace coordinates, module reference and matching external Web3 ID verifier URL. Configure a TLS reverse proxy for the public HTTPS origin and preserve the original `Host` when forwarding to the API loopback port. Keep Prometheus on the operator interface. [Wallet settings and public Testnet acceptance](workspace.md#public-testnet-acceptance)

For production updates and backups use `./infra/backend/manage --production update` and `./infra/backend/manage --production backup`. To inspect or stop this deployment, give Compose the same settings. Run this example in Bash, adding the delivery overlay when the deployment uses private storage.

```bash
settings=(--env-file infra/backend/production.env)
if test -f .env.production; then settings+=(--env-file .env.production); fi
files=(-f compose.backend.yaml -f compose.production.yaml)
# For private storage also run: files+=(-f compose.delivery.yaml --profile signing)
docker compose "${settings[@]}" "${files[@]}" ps -a
docker compose "${settings[@]}" "${files[@]}" logs --tail 50 api worker
```

Use the same arguments with `down` to stop containers while retaining data. Run the original managed `up` command to resume.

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

Set `CSH_API_PORT` and `CSH_PROMETHEUS_PORT` to change host ports. Use `CSH_BACKEND_SECRETS_DIR` for an alternative secrets directory and `CSH_BACKEND_BACKUP_DIR` for archives. Set them in the deployment’s environment file or export them in the shell used for the helper and Compose. The helper resolves relative paths from the repository root. `COMPOSE_PROJECT_NAME` selects a distinct set of volumes and containers. The demo default is `certified-hiring-backend`.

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

Run `python3 tests/backend/check.py` to repeat the demo lifecycle checks locally. It creates two disposable Compose projects on automatically assigned ports, exercises database outages, alert firing and recovery, failed updates and a restore, and removes its own volumes on exit. It also exercises account changes, private data access, concurrent proposals and safe retries. Pass `--browser` after installing the [browser test dependencies](workspace.md#verification) to exercise the UI against the restored database.

Run `python3 tests/backend/compose_production.py` to check the clean catalogue, restart with retained data and confirm an unreachable node and verifier make managed startup fail readiness. Run `python3 tests/backend/compose_delivery.py` for private storage and backup recovery. Both checks use disposable deployments.

## Update the running backend

Check out the desired revision and run the update from the same project and secrets configuration as the existing stack.

```sh
./infra/backend/manage update
```

The helper builds the new images while the current services run and verifies all three credentials over TCP. It pauses the writers, takes a PostgreSQL archive, checks its table of contents, and then runs bootstrap and migrations before starting the new binaries. The command succeeds when all long-running services are healthy. If the pause or backup fails, the helper restarts the application processes that were running before the update. After a migration or startup failure, keep the database and archive, inspect the failed service logs, and deploy a corrected revision. A previous binary can serve a database only if it accepts that database’s migration history.

Add each schema change as a new numbered SQL file under `apps/backend/migrations/`. Keep applied files immutable. Update explicit runtime grants in the migration that introduces a table or column. The migration role owns the schema. The application role can read the migration ledger, update the heartbeat timestamp and access the workspace tables through explicit grants. PostgreSQL major-version upgrades require a separate migration to a fresh volume.

## Back up and restore

`./infra/backend/manage backup` writes a consistent PostgreSQL custom-format archive with ownership, grants, application data and SQLx history. It prints the completed file path. The default directory is `.local/backend/backups/`. Store any backup needed for machine-loss recovery on separate storage. The archive covers the application database. The secrets directory and Prometheus data have separate lifecycles. [PostgreSQL dump format](https://www.postgresql.org/docs/18/app-pgdump.html)

To rehearse database-only recovery, use the source revision appropriate for the archive and a fresh Compose project. Run the following Bash block from the repository root with `DUMP` set to the absolute path of your trusted archive. Set `RECOVERY_MODE` to the source environment, either `production` or `demo`. The restored database gets a separate set of credentials and loopback ports. The rehearsal runs with external integrations disabled.

```bash
(
  set -eu
  : "${DUMP:?set DUMP to the absolute path of the archive}"
  export COMPOSE_DISABLE_ENV_FILE=1
  unset COMPOSE_ENV_FILES COMPOSE_PROFILES OPENAI_API_KEY CSH_TESTNET_NODE CSH_PUBLIC_ORIGIN \
    CSH_NETWORK CSH_MARKET_INDEX CSH_MARKET_SUBINDEX CSH_MARKET_MODULE CSH_VERIFIER_URL
  case "${RECOVERY_MODE:?set RECOVERY_MODE to production or demo}" in
    demo) manager=(); settings=(); files=(-f compose.backend.yaml); export CSH_LOCAL_PERSONAS=true ;;
    production)
      manager=(--production)
      settings=(--env-file infra/backend/production.env)
      files=(-f compose.backend.yaml -f compose.production.yaml)
      export CSH_LOCAL_PERSONAS=false ;;
    *) exit 2 ;;
  esac
  umask 077
  mkdir -p "$PWD/.local"
  recovery=$(mktemp -d "$PWD/.local/recovery-XXXXXXXX")
  export COMPOSE_PROJECT_NAME="csh-restore-$(basename "$recovery" | tr '[:upper:]' '[:lower:]')"
  export CSH_BACKEND_SECRETS_DIR="$recovery/secrets"
  export CSH_BACKEND_BACKUP_DIR="$recovery/backups"
  export CSH_API_PORT=28080 CSH_PROMETHEUS_PORT=29090
  ./infra/backend/manage "${manager[@]}" init
  dc() { docker compose "${settings[@]}" "${files[@]}" "$@"; }
  dc up --build --wait postgres
  dc run --rm --no-deps bootstrap
  dc exec -T postgres \
    pg_restore --single-transaction --exit-on-error -U postgres -d csh < "$DUMP"
  dc up --build --wait
  curl --fail http://127.0.0.1:28080/readyz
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

Without a configured deployment the command starts the backend and private bucket. To run the signer, configure production wallet sign-in, the three marketplace pins and the matching verifier URL, then run `./infra/backend/manage --production --delivery up`. The helper activates the `signing` Compose profile. In the funding flow the buyer and specialist review terms containing the delivery public key. Receipt issuance requires finalized booking and delivery state and a successful full read of the committed bytes. [Deployment settings](#choose-a-deployment)

```sh
docker compose -f compose.backend.yaml -f compose.delivery.yaml --profile signing ps -a
docker compose -f compose.backend.yaml -f compose.delivery.yaml --profile signing logs --tail=100 objects-store objects delivery-grants delivery-signer
./infra/backend/manage --delivery backup
./infra/backend/manage --delivery update
```

The helper also detects an existing delivery volume when running a standard backup or update. During backup it pauses the running application processes and signer, then stops the object store. It saves the PostgreSQL dump, the cold object volume and a checksum manifest as one recovery directory and resumes the previously running services. During update it starts the new release after the checkpoint. The first update from a database-only stack creates a recovery set containing the database alone. Archive data includes private files and storage metadata. Keep it on access-controlled, encrypted storage.

When you configure `CSH_DELIVERY_PUBLIC_KEY` explicitly, the helper checks that it matches the saved signing seed before startup. This also applies to values loaded from a Compose environment file. A local deployment with no chain pins runs the store and keeps the signer stopped.

If the first launch stopped immediately after Compose created both volumes, rerun the same `up` command. The helper can take a database-only checkpoint when PostgreSQL reports no entries to restore in its dump and the cold object volume contains exactly the image's empty filer directory. A retained table, schema grant or file in that directory requires a complete object archive. A failed check leaves the volumes available for recovery.

### Recover a delivery-enabled project

Use an unused Compose project, different loopback ports, the matching protected copy of the full secrets directory and a trusted recovery set. The current manifest records the managed profile. Restore a production set with `--production --delivery` and a base set with `--delivery`. For trusted version 1 sets, select the original profile yourself. Recovery checks the signing key, archive hashes and object archive structure before starting services. It requires fresh database and object volumes, creates the signing role, imports the private objects and database, then runs migrations and starts the services.

```sh
export COMPOSE_PROJECT_NAME=csh-delivery-recovery
export CSH_API_PORT=28080 CSH_PROMETHEUS_PORT=29090
export CSH_BACKEND_SECRETS_DIR=/absolute/path/to/recovered/secrets
# For a production recovery set, also pass --production.
./infra/backend/manage --delivery restore /absolute/path/to/csh-backup-delivery
curl --fail http://127.0.0.1:28080/readyz
```

To exercise the delivery stack locally, run `python3 tests/backend/compose_delivery.py`. It creates two disposable Compose projects, writes matching markers to PostgreSQL and private storage, checks overwrite protection through the internal gateway and recovers both markers from one backup. It also verifies that a second restore into a populated project is refused.

### Verify without a Docker daemon

With the SeaweedFS 4.55 `weed` binary, Python 3.11+, OpenSSL, gzip and curl with AWS SigV4 support, run the storage check below. It creates a disposable store and fresh credentials, checks denied anonymous and read-only writes, tests a failed overwrite, and recovers private bytes from a cold backup. `--wasm` also exercises the real Rust storage client against that bucket, signs the downloaded content, starts review on the compiled contracts and checks the final withdrawal. Build the modules with the repository’s local contract workflow before selecting this option. [SeaweedFS 4.55 release](https://github.com/seaweedfs/seaweedfs/releases/tag/4.55)

```sh
python3 tests/backend/delivery_storage.py --weed /absolute/path/to/weed --wasm
```
