# Deployment and recovery

Use the managed commands from the repository root with Docker Compose and Python 3.11 or newer. Your user needs access to the Docker daemon. The first start initializes credentials and runs migrations before accepting traffic. With a retained database, `up` runs the managed update, which takes a checkpoint before applying the release. [First demo start](../README.md#run-the-demo) · [Offline contract suite](development.md#run-the-contract-suite)

## Choose a deployment

| Environment | Managed start | What to open |
| --- | --- | --- |
| Local demo | `./infra/backend/manage up` | The [demo directory](http://127.0.0.1:8080) offers five synthetic accounts and three sample services. Prometheus listens on loopback port 9090. |
| Production configuration | `./infra/backend/manage --production up` | The [production directory](http://127.0.0.1:18080) starts empty with local impersonation disabled. Prometheus uses port 19090. |
| Local demo with private storage | `./infra/backend/manage --delivery up` | The demo uses its usual ports and adds an internal object store. |
| Production configuration with private storage | `./infra/backend/manage --production --delivery up` | The production configuration uses its usual ports. With the Testnet booking settings below, it also starts the access signer. |

The demo reads `.env`. Production reads `infra/backend/production.env` and optional overrides in the Git-ignored `.env.production`. Exported settings take precedence. The two deployments have separate project names, ports, credentials and volumes. Keep the same project and credentials when restarting, updating or backing up. The helper checks the original mode of a retained PostgreSQL volume.

- Set `CSH_API_PORT` and `CSH_PROMETHEUS_PORT` to change loopback ports. For an independent instance, choose a distinct `COMPOSE_PROJECT_NAME`, unused ports, and separate credentials and backup directories.
- `CSH_BACKEND_SECRETS_DIR` and `CSH_BACKEND_BACKUP_DIR` default to directories under `.local/backend/` for the demo and `.local/production/` for production. Back up credentials separately with restricted access. Changing a password file alone does not rotate its database role.
- For wallet sign-in, set `CSH_PUBLIC_ORIGIN` and `CSH_TESTNET_NODE` in `.env.production`. For booking, set `CSH_MARKET_INDEX`, `CSH_MARKET_SUBINDEX` and `CSH_MARKET_MODULE` to the coordinates and 64-hex module reference of the same deployed marketplace. Supply `CSH_VERIFIER_URL` as the verifier's HTTPS origin reachable from the API container. Configure that verifier with the matching deployment and its own signing key. [Verifier setup](../services/web3id-verifier/README.md) · [Public Testnet acceptance](workspace.md#public-testnet-acceptance)
- Work-enabled contracts require private delivery. Configure a public HTTPS reverse proxy to preserve the original `Host` when forwarding to the API's loopback port. Keep Prometheus on the operator interface.

## Check service health

The API serves the website and marketplace. The worker processes background tasks. PostgreSQL retains their state and Prometheus collects their metrics. The `bootstrap` and `migrate` jobs should exit successfully before the API or worker become ready.

```sh
docker compose -f compose.backend.yaml ps -a
docker compose -f compose.backend.yaml logs --tail=100 bootstrap migrate api worker
curl --fail http://127.0.0.1:8080/readyz
curl --fail http://127.0.0.1:9090/-/ready
```

The API responds with `"status":"ready"` when its configured dependencies are ready. On a demo with private storage, append `-f compose.delivery.yaml` after `-f compose.backend.yaml` for Compose status, logs and shutdown.

For production, use the same settings and files on every Compose command. This Bash example shows how to inspect or stop the project while retaining its volumes.

```bash
settings=(--env-file infra/backend/production.env)
if test -f .env.production; then settings+=(--env-file .env.production); fi
files=(-f compose.backend.yaml -f compose.production.yaml)
# For a deployment with private storage, include the delivery overlay.
# files+=(-f compose.delivery.yaml)
# For a deployment with the Testnet signer, also include its profile.
# files+=(--profile signing)
docker compose "${settings[@]}" "${files[@]}" ps -a
docker compose "${settings[@]}" "${files[@]}" logs --tail=100 api worker
curl --fail http://127.0.0.1:18080/readyz
curl --fail http://127.0.0.1:19090/-/ready
```

Use the same arguments with `down` to stop, and the original managed `up` to resume. An HTTP 200 from `/livez` confirms the process is running. An HTTP 503 from `/readyz` means it cannot currently serve its configured dependencies. Inspect the dependency names in the response, then check the corresponding logs.

| Observation | Where to look |
| --- | --- |
| Database unavailable or migration job failed | PostgreSQL connectivity, the migration log and the release associated with the volume. Worker readiness also requires a successful database write. |
| Node, contracts or verifier unavailable | Testnet node connectivity and finalized head, deployment pins, verifier configuration. |
| Storage or delivery signer unavailable | Storage identity, retained object volume, signing key, signer logs and its connection to the pinned chain and database. |
| A sustained outage | Prometheus exposes `up`, `csh_backend_ready` and `csh_backend_dependency_ready`. The alerts `BackendUnavailable` and `BackendDependencyUnavailable` identify the affected service or dependency. |

## Update the running backend

Check out the intended release and run `./infra/backend/manage update` with the same profile flags as the running instance. For example, use `./infra/backend/manage --production --delivery update` for a production deployment with private files.

The helper builds images while the current services run, checks database credentials, pauses writers, validates a backup and starts the new release. A backup failure resumes the previously running processes. If migration or startup fails, retain the database and pre-update archive, inspect the failed job and deploy a corrected release. Applied migration checksums must match the running release. A PostgreSQL major upgrade requires a separate migration to a fresh volume.

## Back up and restore

Use `./infra/backend/manage backup` with the project's flags. For a database-only deployment it prints the path to a PostgreSQL custom-format dump. With private delivery it prints a recovery directory containing the database, private objects and a checksum manifest. The managed backup also detects a retained delivery volume. Keep backups and the corresponding credentials on separate, access-controlled storage. Prometheus samples have their own volume.

### Recover a database-only project

Use a trusted dump and a release compatible with its migration history. Set `DUMP` to the absolute archive path and `RECOVERY_MODE` to the original mode, `demo` or `production`. This Bash rehearsal creates a fresh project and credentials with integrations disabled. Choose unused loopback ports.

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

Bootstrap creates the roles before import. The final start validates the restored migration history and applies pending migrations. Keep the printed project and credentials paths to manage the recovery deployment.

## Private delivery

Install OpenSSL for private storage setup and gzip for checkpoint verification and recovery. The first `--delivery up` initializes the private bucket credentials and an Ed25519 signing seed. To prepare keys before starting services, run `./infra/backend/manage --production --delivery init` using the target project's settings. The public key is recorded in `delivery_public_key` under the resolved `CSH_BACKEND_SECRETS_DIR`. The helper supplies it to Compose on each managed start. An explicit `CSH_DELIVERY_PUBLIC_KEY` must match it. Bookings bind this delivery key, which must be distinct from the Web3 ID verifier key. Protect a separate copy of the entire secrets directory.

The storage gateway is internal. The API can create private objects once and read them. The signer has a read-only storage credential and issues receipts after checking the finalized booking and reading the committed bytes. A local store without chain pins runs without a signer.

A managed delivery backup pauses writers and stops the store long enough to checkpoint both volumes together, then resumes the previously running services. Startup interrupted before initialization can be retried with the same managed command. If only one volume of an initialized delivery deployment survives, retain it and recover from a matching checkpoint in a fresh project.

### Recover a delivery-enabled project

Select a fresh project, unused ports and the protected copy of the source credentials. Use the original profile and deployment settings. For an offline rehearsal, use a clean environment without wallet pins, external model access or source project overrides. Pass `--production` for a production checkpoint. The helper checks the signing key, manifest profile and archive hashes, imports the database and objects, and starts the services. For a trusted version 1 checkpoint, select its original profile manually.

```sh
export COMPOSE_PROJECT_NAME=csh-delivery-recovery
export CSH_API_PORT=28080 CSH_PROMETHEUS_PORT=29090
export CSH_BACKEND_SECRETS_DIR=/absolute/path/to/recovered/secrets
export CSH_BACKEND_BACKUP_DIR=/absolute/path/to/recovery-backups
./infra/backend/manage --production --delivery restore /absolute/path/to/csh-backup-delivery
curl --fail http://127.0.0.1:28080/readyz
```

Confirm a known booking record and read a known private file through its authorized account. If a restore stops after volume creation, keep the checkpoint, inspect the failed operation and retry in another fresh project. The automated rehearsal checks the restored bytes, signer read access, overwrite refusal and a second restore into a populated project. [Run the deployment checks](development.md#run-the-backend-and-browser-checks)
