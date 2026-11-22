# Local backend operations

The backend has one Rust crate and two processes. The API serves the browser workspace, marketplace API, health checks and metrics over HTTP. The worker records a heartbeat in PostgreSQL so an operator can verify it still has write access. The worker and API share the same release image and embedded migration history. Booking and dispute state remains in the contracts. [Start the backend](../README.md#run-the-marketplace-workspace)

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
