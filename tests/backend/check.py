#!/usr/bin/env python3
"""Exercise the backend on two disposable, independently named Compose projects."""

import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time
from urllib.error import HTTPError, URLError
from urllib.parse import urlencode
from urllib.request import urlopen
from uuid import uuid4


from agent_negotiation import check_agent_negotiation
from agent_worker import check_worker_turns
from avatars import check_avatars
from sessions import check_sessions
from matching import check_matching
from market import check_market

ROOT = Path(__file__).resolve().parents[2]


class Stack:
    def __init__(self, directory, *, delivery=False, production=False):
        self.delivery = delivery
        self.production = production
        external_settings = {"OPENAI_API_KEY", "OPENAI_MODEL", "CSH_TESTNET_NODE", "CSH_PUBLIC_ORIGIN", "CSH_VERIFIER_URL",
                             "CSH_NETWORK", "CSH_LOCAL_PERSONAS", "CSH_MARKET_INDEX", "CSH_MARKET_SUBINDEX", "CSH_MARKET_MODULE",
                             "CSH_DELIVERY_PUBLIC_KEY", "COMPOSE_PROFILES", "COMPOSE_ENV_FILES"}
        self.env = {
            **{k: v for k, v in os.environ.items() if k not in external_settings},
            "COMPOSE_DISABLE_ENV_FILE": "1",
            "COMPOSE_PROJECT_NAME": f"csh-backend-check-{uuid4().hex[:12]}",
            "CSH_BACKEND_SECRETS_DIR": str(directory / "secrets"),
            "CSH_BACKEND_BACKUP_DIR": str(directory / "backups"),
            "CSH_API_PORT": "0",
            "CSH_PROMETHEUS_PORT": "0",
        }
        if not production:
            self.env["CSH_LOCAL_PERSONAS"] = "true"

    def compose(self, *args, **options):
        files = ["-f", "compose.backend.yaml"]
        if self.production:
            files += ["-f", "compose.production.yaml", "--env-file", str(ROOT / "infra/backend/production.env")]
        if self.delivery:
            files += ["-f", "compose.delivery.yaml"]
        return subprocess.run(
            ["docker", "compose", *files, *args],
            cwd=ROOT, env=self.env, check=options.pop("check", True), text=True, **options,
        )

    def manage(self, *args, **options):
        flags = ["--delivery"] if self.delivery else []
        if self.production:
            flags.append("--production")
        return subprocess.run(
            [str(ROOT / "infra/backend/manage"), *flags, *args],
            cwd=ROOT, env=self.env, check=options.pop("check", True), text=True, **options,
        )

    def sql(self, statement):
        result = self.compose(
            "exec", "-T", "postgres", "psql", "-XqAt", "-v", "ON_ERROR_STOP=1",
            "-U", "postgres", "-d", "csh", "-f", "-",
            input=statement, stdout=subprocess.PIPE,
        )
        return result.stdout.strip()

    def url(self, service, port):
        result = self.compose("port", service, str(port), capture_output=True)
        address = result.stdout.strip()
        assert address.startswith("127.0.0.1:"), address
        return f"http://{address}"

    def start(self, *services):
        self.compose("up", "--build", "--wait", "--wait-timeout", "180", *services)

    def cleanup(self):
        self.compose("--profile", "*", "down", "--volumes")
        # Drop only this disposable project's built images. The delivery and
        # archive services share an upstream image with other deployments.
        prefix = self.env["COMPOSE_PROJECT_NAME"] + "-"
        images = subprocess.check_output(
            ["docker", "image", "ls", "--filter", f"reference={prefix}*", "--format", "{{.Repository}}:{{.Tag}}"],
            env=self.env, text=True,
        ).splitlines()
        if images:
            subprocess.run(["docker", "image", "rm", *images], env=self.env, check=True)


def fetch(url):
    try:
        with urlopen(url, timeout=4) as response:
            return response.status, json.load(response)
    except HTTPError as error:
        return error.code, json.load(error)


def eventually(description, check, timeout=60):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        try:
            if check():
                return
        except (URLError, TimeoutError, ConnectionError):
            pass
        time.sleep(1)
    raise RuntimeError(f"Timed out waiting for {description}")


def monitored_targets(prometheus, query):
    status, reply = fetch(prometheus + "/api/v1/query?" + urlencode({"query": query}))
    if status != 200 or reply["status"] != "success":
        raise RuntimeError(f"Prometheus query failed: {reply}")
    return {series["metric"]["job"] for series in reply["data"]["result"]}


def check_runtime_grants(stack):
    assert stack.sql("""
        SELECT NOT has_schema_privilege('csh_app','public','CREATE')
           AND NOT pg_has_role('csh_app','csh_migrator','MEMBER')
           AND NOT has_table_privilege('csh_app','public._sqlx_migrations','UPDATE')
           AND has_column_privilege('csh_app','public.worker_heartbeat','last_seen_at','UPDATE');
    """) == "t"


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
    eventually("both scrape targets", lambda: monitored_targets(prom, "up == 1") == jobs)
    eventually("both services ready", lambda: monitored_targets(prom, "csh_backend_ready == 1") == jobs)
    _, rules = fetch(prom + "/api/v1/rules")
    assert any(r["name"] == "BackendUnavailable"
               for group in rules["data"]["groups"] for r in group["rules"])
    assert source.sql("SELECT last_seen_at IS NOT NULL FROM public.worker_heartbeat WHERE id=1") == "t"
    check_runtime_grants(source)
    check_sessions(api, source.sql)
    check_market(api)
    check_matching(api)
    check_agent_negotiation(api)
    check_worker_turns(api, lambda: source.compose("stop", "worker"),
                       lambda: source.compose("start", "worker"), source.sql)
    check_avatars(api)

    # No revision or checksum may silently change during a repeated migration.
    history_sql = "SELECT version,success,encode(checksum,'hex'),installed_on FROM public._sqlx_migrations ORDER BY version"
    history = source.sql(history_sql)
    assert history
    source.compose("run", "--rm", "--no-deps", "migrate")
    assert source.sql(history_sql) == history
    version, _, checksum, _ = history.splitlines()[0].split("|")
    source.sql(f"UPDATE public._sqlx_migrations SET checksum=decode('00','hex') WHERE version={int(version)}")
    failed = source.compose("run", "--rm", "--no-deps", "migrate", capture_output=True, check=False)
    assert failed.returncode and "previously applied but has been modified" in failed.stdout + failed.stderr
    eventually("checksum mismatch to fail readiness", lambda: fetch(api + "/readyz")[0] == 503)
    rejected = source.manage("update", capture_output=True, check=False)
    assert rejected.returncode and "Update incomplete" in rejected.stderr
    assert not source.compose("ps", "--services", "--status", "running", "api", "worker",
                              capture_output=True).stdout.split()
    assert bytes.fromhex(checksum)
    source.sql(f"UPDATE public._sqlx_migrations SET checksum=decode('{checksum}','hex') WHERE version={int(version)}")
    source.manage("update")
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
