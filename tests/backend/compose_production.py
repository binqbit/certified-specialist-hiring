#!/usr/bin/env python3
"""Run managed production startup and recovery on a disposable local Compose project."""

from pathlib import Path
import tempfile
from urllib.request import Request, urlopen

from compose_stack import Stack, check_runtime_grants, eventually, fetch, monitored_targets


def check_production_access(stack):
    api = stack.url("api", 8080)
    assert fetch(api + "/api/offers") == (200, [])
    status, session = fetch(api + "/api/session")
    assert status == 200 and session["actor"] is None and session["localPersonas"] == []
    assert session["walletNetwork"] is None
    assert fetch(api + "/api/briefs")[0] == 401
    login = Request(api + "/api/session/local", data=b'{"id":"local:client"}',
                    headers={"Content-Type": "application/json", "Origin": api, "X-CSH-Request": "1"})
    assert fetch(login) == (404, {"error": "Local workspaces are disabled."})
    assert stack.sql("""
        SELECT NOT EXISTS (SELECT FROM public.market_offers)
           AND NOT EXISTS (SELECT FROM public.web_sessions)
    """) == "t"
    check_runtime_grants(stack)


def exercise(stack):
    stack.manage("up")
    check_production_access(stack)
    cluster_id = "SELECT system_identifier FROM pg_control_system()"
    original = stack.sql(cluster_id)
    assert original.isdigit()
    stack.compose("down")
    stack.manage("up")
    check_production_access(stack)
    assert stack.sql(cluster_id) == original
    api = stack.url("api", 8080)
    assert fetch(api + "/readyz") == (200, {"status": "ready"})
    with urlopen(api + "/workspace", timeout=5) as page:
        assert page.headers.get_content_type() == "text/html"
        assert b'<div id="root">' in page.read()
    prometheus = stack.url("prometheus", 9090)
    eventually("production API and worker readiness in Prometheus", lambda:
               monitored_targets(prometheus, "csh_backend_ready == 1") == {"api", "worker"})
    archives = list(Path(stack.env["CSH_BACKEND_BACKUP_DIR"]).glob("*.dump"))
    assert len(archives) == 1
    with archives[0].open("rb") as archive:
        assert archive.read(5) == b"PGDMP"


def check_offline_signer(stack):
    # These addresses resolve only inside the individual container's network namespace.
    offline = "http://127.0.0.1:1"
    stack.env.update(CSH_PUBLIC_ORIGIN="http://127.0.0.1", CSH_TESTNET_NODE=offline,
                     CSH_VERIFIER_URL=offline, CSH_MARKET_INDEX="42", CSH_MARKET_SUBINDEX="0",
                     CSH_MARKET_MODULE="11" * 32, RUST_LOG="warn")
    started = stack.manage("up", check=False)
    assert started.returncode != 0, "Managed production startup reported ready with an offline node"
    api = stack.url("api", 8080)
    expected = {"status": "unavailable", "dependencies": {
        "database": "ready", "storage": "ready", "contracts": "unavailable",
        "verifier": "unavailable", "deliverySigner": "unavailable",
    }}
    eventually("missing external dependencies in API readiness", lambda: fetch(api + "/readyz") == (503, expected))
    assert fetch(api + "/livez") == (200, {"status": "alive"})

    def retried():
        logs = stack.compose("--profile", "signing", "logs", "delivery-signer", capture_output=True)
        return logs.stdout.count("delivery signer unavailable") >= 2

    eventually("the offline signer to retry its finalized deployment check", retried, timeout=40)
    running = stack.compose("--profile", "signing", "ps", "--status", "running", "--services", capture_output=True)
    assert "delivery-signer" in running.stdout.splitlines()
    assert stack.sql("""
        SELECT NOT EXISTS (SELECT FROM public.delivery_signer_health)
           AND NOT EXISTS (SELECT FROM public.delivery_receipts)
    """) == "t"
    print(f"Offline deployment: managed startup exited {started.returncode}, /readyz returned 503 and the signer retried.")


def main():
    with tempfile.TemporaryDirectory(prefix="csh-production-check-") as directory:
        stack = Stack(Path(directory), production=True)
        try:
            exercise(stack)
        finally:
            stack.cleanup()
    with tempfile.TemporaryDirectory(prefix="csh-offline-signer-check-") as directory:
        stack = Stack(Path(directory), production=True, delivery=True)
        try:
            check_offline_signer(stack)
        finally:
            stack.cleanup()
    print("Production startup, empty catalogue, disabled local login, monitoring and retained-volume restart passed.")


if __name__ == "__main__":
    main()
