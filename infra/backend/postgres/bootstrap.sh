#!/usr/bin/env bash
set -euo pipefail

if [[ $# -gt 0 && ( $# -ne 1 || $1 != --check ) ]]; then
    echo 'Usage: bootstrap.sh [--check]' >&2
    exit 2
fi

secret_dir=${CSH_BACKEND_SECRETS_DIR:-/run/secrets}
PGPASSWORD=$(<"$secret_dir/postgres_password")
CSH_MIGRATOR_PASSWORD=$(<"$secret_dir/migrator_password")
CSH_RUNTIME_PASSWORD=$(<"$secret_dir/runtime_password")
: "${PGPASSWORD:?empty postgres password}" "${CSH_MIGRATOR_PASSWORD:?empty migrator password}" "${CSH_RUNTIME_PASSWORD:?empty runtime password}"
export PGPASSWORD
export PGDATABASE=${PGDATABASE:-csh}
export PGCONNECT_TIMEOUT=${PGCONNECT_TIMEOUT:-5}

if [[ $# -eq 1 ]]; then
    check_login() {
        local connected
        connected=$(psql -XAtqw --host="${PGHOST:-postgres}" --username="$1" \
            --set=ON_ERROR_STOP=1 --command='SELECT 1 WHERE inet_client_addr() IS NOT NULL')
        if [[ $connected != 1 ]]; then
            printf 'TCP connection required for %s\n' "$1" >&2
            return 1
        fi
    }
    check_login postgres
    # A first startup can stop between initdb and the role transaction. Check
    # every existing password before the checkpoint. Bootstrap creates absent
    # roles afterwards using the same saved credentials.
    roles=$(psql -XAtqw --host="${PGHOST:-postgres}" --username=postgres --set=ON_ERROR_STOP=1 \
        --command="SELECT rolname FROM pg_roles WHERE rolname IN ('csh_migrator','csh_app')")
    for role in $roles; do
        if [[ $role == csh_migrator ]]; then
            PGPASSWORD=$CSH_MIGRATOR_PASSWORD check_login "$role"
        else
            PGPASSWORD=$CSH_RUNTIME_PASSWORD check_login "$role"
        fi
    done
    exit 0
fi

# psql quotes password literals and takes input from the environment instead
# of the command line. Keep the passwords of existing logins on every rerun.
export CSH_MIGRATOR_PASSWORD CSH_RUNTIME_PASSWORD
psql -X --quiet --no-password --username=postgres --set=ON_ERROR_STOP=1 <<'SQL'
BEGIN;
SELECT pg_advisory_xact_lock(hashtextextended('csh.role-bootstrap', 0));
SELECT NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'csh_migrator') AS create_migrator,
       NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'csh_app') AS create_runtime
\gset

\if :create_migrator
    \getenv migrator_password CSH_MIGRATOR_PASSWORD
    CREATE ROLE csh_migrator LOGIN PASSWORD :'migrator_password';
\endif
\if :create_runtime
    \getenv runtime_password CSH_RUNTIME_PASSWORD
    CREATE ROLE csh_app LOGIN PASSWORD :'runtime_password';
\endif

ALTER DATABASE :"DBNAME" OWNER TO csh_migrator;
REVOKE ALL ON DATABASE :"DBNAME" FROM PUBLIC;
GRANT CONNECT ON DATABASE :"DBNAME" TO csh_app;
REVOKE ALL ON SCHEMA public FROM PUBLIC;
GRANT USAGE ON SCHEMA public TO csh_app;
COMMIT;
SQL
