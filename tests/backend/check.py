#!/usr/bin/env python3
"""Exercise the backend on two disposable, independently named Compose projects."""

import argparse
import os
from pathlib import Path
import subprocess
import tempfile
from uuid import uuid4

from agent_negotiation import check_agent_negotiation
from agent_worker import check_worker_turns
from avatars import check_avatars
from compose_stack import ROOT, Stack, check_runtime_grants, eventually, fetch, monitored_targets
from sessions import check_sessions
from matching import check_matching
from market import check_market


def server_start_ticks(stack):
    # Linux /proc field 22 identifies when PID 1 in each container was started.
    return {
        role: stack.compose("exec", "-T", role, "cat", "/proc/1/stat",
                            capture_output=True).stdout.split()[21]
        for role in ("api", "worker")
    }


def check_credential_preflight(stack):
    starts = server_start_ticks(stack)
    password = Path(stack.env["CSH_BACKEND_SECRETS_DIR"]) / "runtime_password"
    with tempfile.TemporaryDirectory(dir=password.parent) as tmp:
        missing = Path(tmp) / "missing"
        rejected = subprocess.run(
            [str(ROOT / "infra/backend/manage"), "up"], cwd=ROOT,
            env={**stack.env, "CSH_BACKEND_SECRETS_DIR": str(missing)},
            capture_output=True, text=True,
        )
        assert rejected.returncode and "credentials for the retained PostgreSQL volume" in rejected.stderr
        assert not missing.exists()
        original = Path(tmp) / "original"
        original.hardlink_to(password)
        invalid = Path(tmp) / "invalid"
        invalid.write_text(uuid4().hex + uuid4().hex + "\n", encoding="ascii")
        invalid.chmod(0o444)
        # Existing containers keep the original bind mount. New update jobs read this file.
        invalid.replace(password)
        try:
            failed = stack.manage("update", capture_output=True, check=False)
            assert failed.returncode and 'password authentication failed for user "csh_app"' in (
                failed.stdout + failed.stderr
            )
            assert server_start_ticks(stack) == starts
        finally:
            original.replace(password)


def exercise(source, restore):
    source.manage("init")
    # Simulate a launch interrupted after initdb, before the role bootstrap.
    source.start("postgres")
    source.manage("up")
    api = source.url("api", 8080)
    prom = source.url("prometheus", 9090)
    assert fetch(api + "/livez") == (200, {"status": "alive"})
    assert fetch(api + "/readyz") == (200, {"status": "ready"})
    jobs = {"api", "worker"}
    eventually("both services scraped and ready", lambda:
               monitored_targets(prom, "(csh_backend_ready == 1) and (up == 1)") == jobs)
    assert source.sql("SELECT last_seen_at IS NOT NULL FROM public.worker_heartbeat WHERE id=1") == "t"
    check_runtime_grants(source)
    check_sessions(api, source.sql)
    check_market(api)
    check_matching(api)
    check_agent_negotiation(api)
    check_worker_turns(api, lambda: source.compose("stop", "worker"),
                       lambda: source.compose("start", "worker"), source.sql)
    check_avatars(api)

    # Inspect the same migration that gates the managed update.
    history_sql = "SELECT version,success,encode(checksum,'hex'),installed_on FROM public._sqlx_migrations ORDER BY version"
    history = source.sql(history_sql)
    assert history
    version, _, checksum, _ = history.splitlines()[0].split("|")
    source.sql(f"UPDATE public._sqlx_migrations SET checksum=decode('00','hex') WHERE version={int(version)}")
    eventually("checksum mismatch to fail readiness", lambda: fetch(api + "/readyz")[0] == 503)
    rejected = source.manage("update", capture_output=True, check=False)
    assert rejected.returncode and "Update incomplete" in rejected.stderr
    exit_code = source.compose("ps", "--all", "--format", "{{.ExitCode}}", "migrate", capture_output=True)
    assert int(exit_code.stdout.strip()) > 0
    migration = source.compose("logs", "migrate", capture_output=True)
    assert "previously applied but has been modified" in migration.stdout + migration.stderr
    assert not source.compose("ps", "--services", "--status", "running", "api", "worker",
                              capture_output=True).stdout.split()
    assert bytes.fromhex(checksum)
    source.sql(f"UPDATE public._sqlx_migrations SET checksum=decode('{checksum}','hex') WHERE version={int(version)}")
    source.manage("update")
    assert source.sql(history_sql) == history
    # Recreated services can receive new ephemeral host ports.
    api = source.url("api", 8080)
    prom = source.url("prometheus", 9090)
    assert fetch(api + "/readyz")[0] == 200

    source.compose("stop", "postgres")
    eventually("DB outage readiness", lambda: fetch(api + "/readyz")[0] == 503)
    assert fetch(api + "/livez") == (200, {"status": "alive"})
    eventually("DB outage in monitoring", lambda: monitored_targets(prom, "csh_backend_ready == 0") == jobs)
    firing = 'ALERTS{alertname="BackendUnavailable",alertstate="firing"} == 1'
    eventually("both sustained-outage alerts to fire",
               lambda: monitored_targets(prom, firing) == jobs, timeout=110)
    source.compose("start", "postgres")
    eventually("database reconnect", lambda: monitored_targets(prom, "csh_backend_ready == 1") == jobs)
    eventually("both alerts to resolve", lambda: not monitored_targets(prom, firing))

    # An independent marker proves that both the named volume and a fresh restore retain data.
    marker = uuid4().hex
    source.sql("CREATE TABLE public.restore_check (value text PRIMARY KEY);"
               f"INSERT INTO public.restore_check VALUES ('{marker}');")
    archive = Path(source.manage("backup", stdout=subprocess.PIPE).stdout.strip())
    with archive.open("rb") as stream:
        assert stream.read(5) == b"PGDMP"
    archives = set(archive.parent.glob("*.dump"))
    check_credential_preflight(source)
    assert set(archive.parent.glob("*.dump")) == archives
    # An unwritable backup destination aborts the release after writers are paused.
    # Reuse the archive itself as a non-directory, leaving the valid dump intact.
    failed = subprocess.run(
        [str(ROOT / "infra/backend/manage"), "update"], cwd=ROOT,
        env={**source.env, "CSH_BACKEND_BACKUP_DIR": str(archive)},
        capture_output=True, text=True,
    )
    assert failed.returncode and str(archive) in failed.stderr
    assert fetch(source.url("api", 8080) + "/readyz")[0] == 200
    source.compose("exec", "-T", "worker", "curl", "--fail", "--silent",
                   "http://127.0.0.1:8080/readyz")
    source.manage("update")
    assert len(set(archive.parent.glob("*.dump")) - archives) == 1
    assert fetch(source.url("api", 8080) + "/readyz")[0] == 200
    assert source.sql("SELECT value FROM public.restore_check") == marker
    assert source.sql(history_sql) == history
    source.compose("down")
    source.manage("up")
    assert fetch(source.url("api", 8080) + "/readyz")[0] == 200
    assert source.sql("SELECT value FROM public.restore_check") == marker

    restore.manage("init")
    restore.start("postgres")
    restore.compose("run", "--rm", "--no-deps", "bootstrap")
    with archive.open("rb") as stream:
        restore.compose("exec", "-T", "postgres", "pg_restore", "--single-transaction",
                        "--exit-on-error", "-U", "postgres", "-d", "csh", stdin=stream)
    restore.start()
    assert fetch(restore.url("api", 8080) + "/readyz")[0] == 200
    assert restore.sql("SELECT value FROM public.restore_check") == marker
    assert restore.sql(history_sql) == history
    check_runtime_grants(restore)


def main():
    args = argparse.ArgumentParser()
    args.add_argument("--browser", action="store_true", help="run Playwright against the restored disposable stack")
    run_browser = args.parse_args().browser
    with tempfile.TemporaryDirectory(prefix="csh-backend-check-") as tmp:
        source, restore = (Stack(Path(tmp) / name) for name in ("source", "restore"))
        try:
            exercise(source, restore)
            if run_browser:
                subprocess.run(["npm", "test"], cwd=ROOT / "tests/e2e", check=True,
                               env={**os.environ, "CSH_WEB_BASE_URL": restore.url("api", 8080)})
        except BaseException:
            for stack in (source, restore):
                stack.compose("ps", "-a", check=False)
                stack.compose("logs", "--tail", "30", check=False)
            raise
        finally:
            failures = []
            for stack in (source, restore):
                try:
                    stack.cleanup()
                except subprocess.CalledProcessError:
                    failures.append(stack.env["COMPOSE_PROJECT_NAME"])
            if failures:
                raise RuntimeError(f"Could not clean up test projects: {', '.join(failures)}")
    print("Backend startup, monitoring, migrations, recovery, update and restore passed.")


if __name__ == "__main__":
    main()
