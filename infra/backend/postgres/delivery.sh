#!/usr/bin/env bash
set -euo pipefail
mode=${1:---grant}
[[ $# -le 1 && ( $mode == --role || $mode == --grant || $mode == --check ) ]] || exit 2
secret_dir=${CSH_BACKEND_SECRETS_DIR:-/run/secrets}
export PGDATABASE=${PGDATABASE:-csh} PGCONNECT_TIMEOUT=5
PGPASSWORD=$(<"$secret_dir/postgres_password")
CSH_DELIVERY_PASSWORD=$(<"$secret_dir/delivery_password")
export PGPASSWORD CSH_DELIVERY_PASSWORD
: "${PGPASSWORD:?}" "${CSH_DELIVERY_PASSWORD:?}"
if [[ $mode == --check ]]; then
    exists=$(psql -XAtqw --username=postgres --set=ON_ERROR_STOP=1 \
        --command="SELECT EXISTS (SELECT FROM pg_roles WHERE rolname='csh_delivery')")
    if [[ $exists == t ]]; then
        PGPASSWORD=$CSH_DELIVERY_PASSWORD psql -Xqtw --host="${PGHOST:-postgres}" --username=csh_delivery --command='SELECT 1' >/dev/null
    fi
    exit 0
fi
psql -Xqw --username=postgres --set=ON_ERROR_STOP=1 <<'SQL'
BEGIN;
SELECT pg_advisory_xact_lock(hashtextextended('csh.role-bootstrap',0));
SELECT NOT EXISTS (SELECT FROM pg_roles WHERE rolname='csh_delivery') AS create_signer
\gset
\if :create_signer
    \getenv password CSH_DELIVERY_PASSWORD
    CREATE ROLE csh_delivery LOGIN PASSWORD :'password';
\endif
GRANT CONNECT ON DATABASE :"DBNAME" TO csh_delivery;
GRANT USAGE ON SCHEMA public TO csh_delivery;
COMMIT;
SQL
# Verify the stored credential before changing grants. Existing role passwords are preserved.
PGPASSWORD=$CSH_DELIVERY_PASSWORD psql -Xqtw --host="${PGHOST:-postgres}" --username=csh_delivery --command='SELECT 1' >/dev/null
if [[ $mode == --grant ]]; then
    psql -Xqw --username=postgres --set=ON_ERROR_STOP=1 <<'SQL'
BEGIN;
GRANT SELECT ON public.delivery_recipients,public.delivery_receipts,public.delivery_checks TO csh_delivery;
GRANT SELECT, INSERT(deployment, public_key), UPDATE(last_seen_at) ON public.delivery_signer_health TO csh_delivery;
GRANT UPDATE(next_read) ON public.delivery_checks TO csh_delivery;
GRANT INSERT ON public.delivery_receipts TO csh_delivery;
COMMIT;
SQL
fi
