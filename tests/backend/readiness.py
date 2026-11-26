"""Exercise the API's degraded wallet and delivery profiles on the disposable database."""
import json
from pathlib import Path
import socket
import subprocess
import time
import urllib.error
import urllib.request


def integration_readiness(root, directory, env):
    directory = Path(directory)
    for name in ("postgres_password", "delivery_password"):
        (directory / name).write_text("disposable-socket-only", encoding="ascii")
    subprocess.run([root / "infra/backend/postgres/delivery.sh"], check=True,
                   stdout=subprocess.DEVNULL, env={**env, "CSH_BACKEND_SECRETS_DIR": str(directory)})

    def sql(command):
        return subprocess.check_output(["psql", "-XAtqw", "-v", "ON_ERROR_STOP=1", "-c", command],
                                       env=env, text=True).strip()

    assert sql("SELECT NOT has_column_privilege('csh_app','public.delivery_signer_health',"
               "'last_seen_at','UPDATE')") == "t"
    # A reserved, non-listening socket keeps unrelated processes away from the test node address.
    with socket.socket() as offline, socket.socket() as available:
        offline.bind(("127.0.0.1", 0))
        available.bind(("127.0.0.1", 0))
        origin = "http://127.0.0.1:" + str(available.getsockname()[1])
        absent = "http://127.0.0.1:" + str(offline.getsockname()[1])
        available.close()
        public_key = "22" * 32
        module = "11" * 32
        settings = {**env, "POSTGRES_USER": "csh_app", "CSH_LOCAL_PERSONAS": "false",
                    "CSH_PUBLIC_ORIGIN": origin, "CSH_LISTEN": origin.split("//")[1],
                    "CSH_TESTNET_NODE": absent, "CSH_VERIFIER_URL": absent,
                    "CSH_MARKET_INDEX": "42", "CSH_MARKET_SUBINDEX": "0", "CSH_MARKET_MODULE": module,
                    "CSH_S3_ENDPOINT": absent, "CSH_S3_BUCKET": "csh-delivery",
                    "CSH_S3_ACCESS_KEY_FILE": str(directory / "delivery_password"),
                    "CSH_S3_SECRET_KEY_FILE": str(directory / "delivery_password"),
                    "CSH_DELIVERY_PUBLIC_KEY": public_key}
        # Use Cargo's executable path even when builds use a custom target directory.
        build = subprocess.check_output(["cargo", "build", "--locked", "-p", "backend", "--bin", "api",
                                         "--message-format=json"], cwd=root, env=env, text=True)
        api = next(event["executable"] for line in build.splitlines()
                   if (event := json.loads(line)).get("executable") and event["target"]["name"] == "api")
        with (directory / "readiness.log").open("w") as log:
            proc = subprocess.Popen([api], env=settings, cwd=root, stdout=log, stderr=log)
            try:
                def expect(signer):
                    deadline = time.monotonic() + 22
                    while time.monotonic() < deadline:
                        if proc.poll() is not None:
                            raise AssertionError("wallet API exited during readiness check")
                        try:
                            result = urllib.request.urlopen(origin + "/readyz", timeout=2)
                        except urllib.error.HTTPError as error:
                            assert error.code == 503
                            result = error
                        except urllib.error.URLError:
                            time.sleep(0.1)
                            continue
                        with result:
                            report = json.load(result)
                        if report.get("dependencies", {}).get("deliverySigner") == signer:
                            assert report == {"status": "unavailable", "dependencies": {
                                "database": "ready", "storage": "unavailable", "contracts": "unavailable",
                                "verifier": "unavailable", "deliverySigner": signer}}
                            return
                        time.sleep(0.2)
                    raise AssertionError(f"missing signer state: {signer}")

                deployment = f"testnet/42/0/{module}"
                def heartbeat(key):
                    sql(f"SET ROLE csh_delivery; INSERT INTO public.delivery_signer_health(deployment,public_key) "
                        f"VALUES('{deployment}',decode('{key}','hex')) ON CONFLICT(deployment,public_key) "
                        "DO UPDATE SET last_seen_at=clock_timestamp()")
                heartbeat("33" * 32)
                expect("unavailable")
                heartbeat(public_key)
                expect("ready")
                sql("UPDATE public.delivery_signer_health SET last_seen_at=pg_postmaster_start_time()-interval '1 second'")
                expect("unavailable")
                heartbeat(public_key)
                expect("ready")
                sql("UPDATE public.delivery_signer_health SET last_seen_at=clock_timestamp()-interval '90 seconds'")
                expect("unavailable")
                with urllib.request.urlopen(origin + "/metrics", timeout=2) as metrics:
                    assert 'csh_backend_dependency_ready{dependency="deliverySigner"} 0' in metrics.read().decode()
                with urllib.request.urlopen(origin + "/livez", timeout=2) as live:
                    assert json.load(live) == {"status": "alive"}
                print("wallet dependencies and signer expiry ... ok", flush=True)
            finally:
                proc.terminate()
                try:
                    proc.wait(timeout=8)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    proc.wait()
