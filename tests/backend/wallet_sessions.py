#!/usr/bin/env python3
"""Run the Rust wallet session integration test on a private PostgreSQL Unix socket."""

import os
from pathlib import Path
import shlex
import shutil
import subprocess
import tempfile
from urllib.parse import urlencode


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
            return subprocess.run(args, cwd=ROOT, env=env, check=True, **kwargs)

        # Trust applies only to this OS user's private socket directory. TCP is disabled.
        run(["initdb", "-D", data, "-U", "postgres", "--auth-local=trust", "--auth-host=reject",
             "--no-locale", "--encoding=UTF8"], stdout=subprocess.DEVNULL)
        options = shlex.join(["-h", "", "-k", tmp, "-p", "5432"])
        run(["pg_ctl", "-D", data, "-l", Path(tmp) / "postgres.log", "-w", "-o", options, "start"])
        try:
            migrations = ROOT / "apps/backend/migrations"
            run(["psql", "-X", "-v", "ON_ERROR_STOP=1", "-c", "CREATE ROLE csh_app LOGIN",
                 "-f", migrations / "0002_identity.sql",
                 "-f", migrations / "0006_profile_avatars.sql"], stdout=subprocess.DEVNULL)
            env["CSH_TEST_DATABASE_URL"] = "postgresql://csh_app@localhost/postgres?" + urlencode({"host": tmp})
            run(["cargo", "test", "--locked", "-p", "backend", "--lib",
                 "identity::wallet::tests::wallet_challenge_consumption_and_session_rotation_in_postgres",
                 "--", "--exact", "--ignored"])
        finally:
            run(["pg_ctl", "-D", data, "-w", "-m", "fast", "stop"])


if __name__ == "__main__":
    main()
