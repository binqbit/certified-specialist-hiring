#!/usr/bin/env python3
"""Exercise the local S3 boundary and restore using a pinned SeaweedFS binary."""

import argparse
from contextlib import contextmanager
import hashlib
import os
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "infra/backend"))
import delivery_ops  # noqa: E402


def available_port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


@contextmanager
def node(binary, directory, identities):
    port = available_port()
    filer_port = available_port()
    directory.mkdir(exist_ok=True)
    args = ["mini", f"-dir={directory}", "-ip=127.0.0.1", "-ip.bind=127.0.0.1",
            f"-s3.port={port}", f"-s3.port.grpc={available_port()}",
            f"-filer.port={filer_port}", f"-filer.port.grpc={available_port()}",
            "-s3.port.iceberg=0", "-s3.port.lance=0", "-admin.ui=false", "-webdav=false",
            "-s3.autoCreateBucket=false", "-s3.iam.readOnly=true",
            "-bucket=csh-delivery", f"-s3.config={identities}"]
    env = {k: v for k, v in os.environ.items() if k.lower() != "debug"}
    with tempfile.TemporaryFile() as logs:
        proc = subprocess.Popen([binary, *args], cwd=directory, env=env, stdout=logs, stderr=logs)
        try:
            endpoint = f"http://127.0.0.1:{port}"
            for _ in range(200):
                if proc.poll() is not None:
                    raise RuntimeError("Local S3 node exited before startup")
                if subprocess.run(["curl", "-q", "-fsS", "--max-time", "1", endpoint + "/status",
                                   f"http://127.0.0.1:{filer_port}/buckets/csh-delivery/"],
                                  stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL).returncode == 0:
                    break
                time.sleep(0.2)
            else:
                raise RuntimeError("Local S3 node did not become ready")
            yield endpoint
        finally:
            proc.terminate()
            proc.wait(timeout=45)


def request(root, endpoint, role, method, expected, path, body=b""):
    response = root / "response"
    payload = root / "payload"
    payload.write_bytes(body)
    args = ["curl", "-q", "-sS", "-X", method, "--max-time", "10", "-o", response,
            "-w", "%{http_code}", endpoint + "/csh-delivery/" + path]
    config = ""
    if role:
        def credential(field):
            return (root / "secrets" / "delivery" / f"s3_{role}_{field}").read_text().strip()
        config = f'user = "{credential("id")}:{credential("secret")}"\n'
        args += ["--config", "-", "--aws-sigv4", "aws:amz:us-east-1:s3",
                 "-H", "x-amz-content-sha256: " + hashlib.sha256(body).hexdigest()]
    if method == "PUT":
        args += ["-H", "If-None-Match: *", "--data-binary", "@" + str(payload)]
    code = subprocess.check_output(args, input=config, text=True)
    assert code == str(expected), (role, method, path, code)
    return response.read_bytes()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--weed", type=Path, required=True)
    parser.add_argument("--wasm", action="store_true", help="verify Rust object access through a funded Wasm booking")
    args = parser.parse_args()
    binary = args.weed.resolve()
    with tempfile.TemporaryDirectory(prefix="csh-delivery-test-") as tmp:
        root = Path(tmp)
        secrets = root / "secrets"
        env = {**os.environ, "CSH_BACKEND_SECRETS_DIR": str(secrets)}
        for _ in range(2):
            subprocess.run([ROOT / "infra/backend/manage", "--delivery", "init"], env=env, check=True)
        identities = secrets / "delivery/s3_identities"
        material = b"private delivery bytes"
        with node(binary, root / "store", identities) as endpoint:
            request(root, endpoint, None, "GET", 403, "work/example")
            request(root, endpoint, "api", "PUT", 200, "work/example", material)
            request(root, endpoint, "api", "PUT", 412, "work/example", b"other bytes")
            assert request(root, endpoint, "signer", "GET", 200, "work/example") == material
            request(root, endpoint, "signer", "PUT", 403, "work/other", b"other bytes")
            request(root, endpoint, "signer", "DELETE", 403, "work/example")
            request(root, endpoint, "api", "PUT", 403, "outside", b"other bytes")
            assert request(root, endpoint, "api", "GET", 200, "work/example") == material
            if args.wasm:
                store_env = {**os.environ, "CSH_S3_ENDPOINT": endpoint, "CSH_S3_BUCKET": "csh-delivery",
                             "CSH_S3_REGION": "us-east-1", "CSH_S3_ACCESS_KEY_FILE": str(secrets / "delivery/s3_api_id"),
                             "CSH_S3_SECRET_KEY_FILE": str(secrets / "delivery/s3_api_secret")}
                test = "booking::work::signing::tests::downloadable_object_starts_review_and_enables_withdrawal"
                result = subprocess.run(["cargo", "test", "--locked", "-p", "backend", "--lib",
                                         test, "--", "--exact", "--ignored"], cwd=ROOT, env=store_env,
                                        check=True, stdout=subprocess.PIPE, text=True)
                print(result.stdout, end="")
                if "1 passed" not in result.stdout:
                    raise RuntimeError("Expected one matching storage-to-Wasm test")
        archive = root / "objects.tar.gz"
        subprocess.run(["tar", "-C", root / "store", "-czf", archive, "."], check=True)
        delivery_ops.validate_tar(archive)
        restored = root / "restored"
        restored.mkdir()
        subprocess.run(["tar", "-C", restored, "-xzf", archive], check=True)
        with node(binary, restored, identities) as endpoint:
            assert request(root, endpoint, "signer", "GET", 200, "work/example") == material
            request(root, endpoint, "api", "PUT", 412, "work/example", b"other bytes")
        print("Private signed object access, conditional writes and cold recovery passed.")


if __name__ == "__main__":
    main()
