#!/usr/bin/env python3
"""Exercise wallet, marketplace and model-worker scenarios on private PostgreSQL."""

import json
import os
from pathlib import Path
import shlex
import shutil
import subprocess
import tempfile
from urllib.parse import urlencode

from readiness import integration_readiness
from rust_tests import run_postgres_tests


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
            run(["psql", "-X", "-v", "ON_ERROR_STOP=1", "-c", "CREATE ROLE csh_app LOGIN"],
                stdout=subprocess.DEVNULL)
            password = Path(tmp) / "local_password"
            password.touch(mode=0o600)
            password.write_text("private-socket", encoding="ascii")
            env.update(POSTGRES_HOST=tmp, POSTGRES_PORT="5432", POSTGRES_USER="postgres",
                       POSTGRES_DB="postgres", POSTGRES_PASSWORD_FILE=str(password),
                       CSH_LOCAL_PERSONAS="false")
            build = run(["cargo", "build", "--locked", "-p", "backend", "--bin", "api",
                         "--message-format=json-render-diagnostics"], stdout=subprocess.PIPE, text=True)
            api, = (event["executable"] for line in build.stdout.splitlines()
                    if (event := json.loads(line)).get("executable") and event["target"]["name"] == "api")
            run([api, "migrate"])
            integration_readiness(api, ROOT, tmp, env)
            env["CSH_TEST_DATABASE_URL"] = "postgresql://csh_app@localhost/postgres?" + urlencode({"host": tmp})
            run_postgres_tests(env)
        finally:
            run(["pg_ctl", "-D", data, "-w", "-m", "fast", "stop"])


if __name__ == "__main__":
    main()
