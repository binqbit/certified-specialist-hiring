"""Disposable Compose projects and health checks shared by the deployment scenarios."""

import json
import os
from pathlib import Path
import subprocess
import time
from urllib.error import HTTPError, URLError
from urllib.parse import urlencode
from urllib.request import urlopen
from uuid import uuid4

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
