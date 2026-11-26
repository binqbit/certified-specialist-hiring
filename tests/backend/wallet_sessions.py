#!/usr/bin/env python3
"""Exercise wallet, marketplace and model-worker scenarios on private PostgreSQL."""

import os
from pathlib import Path
import shlex
import shutil
import subprocess
import tempfile
from urllib.parse import urlencode

from readiness import integration_readiness


ROOT = Path(__file__).resolve().parents[2]


def main():
    initdb = shutil.which("initdb")
    binaries = str(Path(initdb).resolve().parent) if initdb else subprocess.check_output(
        ["pg_config", "--bindir"], text=True
    ).strip()
    with tempfile.TemporaryDirectory(prefix="csh-wallet-") as tmp:
        data = Path(tmp) / "data"
        env = {**os.environ, "PATH": binaries + os.pathsep + os.environ["PATH"],
               "PGHOST": tmp, "PGUSER": "postgres", "PGDATABASE": "postgres", "PGPORT": "5432"}

        def run(args, **kwargs):
            return subprocess.run(args, cwd=ROOT, env=env, check=kwargs.pop("check", True), **kwargs)

        # Trust applies only to this OS user's private socket directory. TCP is disabled.
        run(["initdb", "-D", data, "-U", "postgres", "--auth-local=trust", "--auth-host=reject",
             "--no-locale", "--encoding=UTF8"], stdout=subprocess.DEVNULL)
        options = shlex.join(["-h", "", "-k", tmp, "-p", "5432"])
        run(["pg_ctl", "-D", data, "-l", Path(tmp) / "postgres.log", "-w", "-o", options, "start"])
        try:
            run(["psql", "-X", "-v", "ON_ERROR_STOP=1", "-c", "CREATE ROLE csh_app LOGIN"],
                stdout=subprocess.DEVNULL)
            password = Path(tmp) / "local_password"
            password.touch(mode=0o600)
            password.write_text("private-socket", encoding="ascii")
            env.update(POSTGRES_HOST=tmp, POSTGRES_PORT="5432", POSTGRES_USER="postgres",
                       POSTGRES_DB="postgres", POSTGRES_PASSWORD_FILE=str(password),
                       CSH_LOCAL_PERSONAS="false")
            run(["cargo", "run", "--locked", "-p", "backend", "--bin", "api", "--", "migrate"])
            integration_readiness(ROOT, tmp, env)
            env["CSH_TEST_DATABASE_URL"] = "postgresql://csh_app@localhost/postgres?" + urlencode({"host": tmp})
            for scenario in ("identity::wallet::tests::wallet_challenge_consumption_and_session_rotation_in_postgres",
                             "market::accounts::tests::account_aliases_show_only_the_same_public_material_in_postgres",
                             "booking::index::tests::cursor_preserves_latest_finalized_state_after_delayed_reads",
                             "booking::registry::tests::published_lists_preserve_latest_revision_and_page_within_deployment",
                             "booking::attempts::worker::tests::interrupted_wallet_attempts_are_owned_idempotent_and_reconciled_in_postgres",
                             "market::agents::brief_draft::tests::private_draft_stays_a_suggestion_in_postgres",
                             "market::evidence::tests::checked_sources_cannot_be_forged_or_borrowed",
                             "market::agents::candidate_analysis::tests::private_match_analysis_uses_checked_offers_in_postgres",
                             "market::agents::negotiation::jobs::tests::model_negotiates_with_two_owners_and_stops_after_revocation",
                             "market::agents::context::assessment::tests::private_assessments_and_participant_replies_in_postgres",
                             "market::agents::proposal_research::tests::private_proposal_research_does_not_authorize_negotiation"):
                result = run(["cargo", "test", "--locked", "-p", "backend", "--lib", scenario,
                              "--", "--exact", "--ignored", "--format", "pretty"],
                             stdout=subprocess.PIPE, text=True, check=False)
                print(result.stdout, flush=True)
                result.check_returncode()
                if f"test {scenario} ... ok" not in result.stdout.splitlines():
                    raise RuntimeError(f"PostgreSQL scenario did not run: {scenario}")
        finally:
            run(["pg_ctl", "-D", data, "-w", "-m", "fast", "stop"])


if __name__ == "__main__":
    main()
