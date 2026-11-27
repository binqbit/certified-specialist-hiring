#!/usr/bin/env python3
"""Exercise coordinated database and private object recovery in disposable Compose projects."""

import hashlib
import json
from pathlib import Path
import subprocess
import tempfile
from uuid import uuid4

from compose_stack import Stack, fetch


def object_request(stack, method, body="", *, conditional=False, signer=False):
    # Read the mounted Compose secrets inside the selected service. Only the status
    # and the synthetic object body travel back through the test runner.
    checksum = hashlib.sha256(body.encode("ascii")).hexdigest()
    script = r"""
        method=$1
        body=$2
        checksum=$3
        conditional=$4
        set -- -qsS --max-time 15 --config - --aws-sigv4 "aws:amz:$CSH_S3_REGION:s3"
        set -- "$@" -X "$method" -H "x-amz-content-sha256: $checksum"
        if [ "$method" = PUT ]; then set -- "$@" --data-binary "$body"; fi
        if [ "$conditional" = yes ]; then set -- "$@" -H 'If-None-Match: *'; fi
        printf 'user = "%s:%s"\n' "$(cat "$CSH_S3_ACCESS_KEY_FILE")" "$(cat "$CSH_S3_SECRET_KEY_FILE")" |
          curl "$@" -w '\n%{http_code}' "$CSH_S3_ENDPOINT/$CSH_S3_BUCKET/work/compose-recovery"
    """
    # The local delivery profile keeps the signing worker disabled. Run only
    # its S3 client with the signer's actual secrets and network.
    if signer:
        command = ("--profile", "signing", "run", "--rm", "--no-deps", "-T", "--entrypoint", "sh", "delivery-signer")
    else:
        command = ("exec", "-T", "api", "sh")
    result = stack.compose(*command, "-ec", script, "probe", method,
                           body, checksum, "yes" if conditional else "no",
                           stdout=subprocess.PIPE)
    payload, status = result.stdout.rsplit("\n", 1)
    return int(status), payload


def assert_recovered(stack, database_marker, object_marker):
    code, readiness = fetch(stack.url("api", 8080) + "/readyz")
    assert code == 200 and readiness["status"] == "ready", readiness
    assert readiness["dependencies"]["storage"] == "ready", readiness
    state = stack.sql("""
        SELECT value FROM public.restore_check;
        SELECT has_table_privilege('csh_delivery','public.delivery_receipts','INSERT')
            AND NOT has_table_privilege('csh_app','public.delivery_receipts','INSERT');
    """).splitlines()
    assert state == [database_marker, "t"], state
    assert object_request(stack, "GET") == (200, object_marker)


def check_signer_settings(stack, directory):
    # These paths only render the project. They must work even while the daemon
    # is offline, and must honor a key pin loaded from a Compose env file.
    stack.manage("init")
    envfile = directory / "settings.env"
    pinned = "0" * 64
    envfile.write_text(f"CSH_DELIVERY_PUBLIC_KEY={pinned}\n", encoding="ascii")
    original = stack.env
    try:
        stack.env = {**original, "COMPOSE_ENV_FILES": str(envfile)}
        stack.env.pop("COMPOSE_DISABLE_ENV_FILE")
        mismatch = stack.manage("init", capture_output=True, check=False)
        assert mismatch.returncode and "differs from the saved delivery seed" in mismatch.stderr
        stack.env = {**original, "COMPOSE_PROFILES": "signing"}
        missing = stack.manage("init", capture_output=True, check=False)
        assert missing.returncode and "to enable signing" in missing.stderr
    finally:
        stack.env = original


def bootstrap_start_times(stack):
    ids = stack.compose("ps", "-a", "-q", "bootstrap", "migrate", "delivery-grants",
                        capture_output=True).stdout.split()
    assert len(ids) == 3
    return subprocess.check_output(["docker", "inspect", "--format", "{{.Id}} {{.State.StartedAt}}",
                                    *sorted(ids)], env=stack.env, text=True)


def check_interrupted_start(stack):
    # Compose has allocated both volumes, but the store never started.
    stack.compose("create", "--build", "postgres", "objects-store")
    stack.compose("up", "--no-deps", "--no-build", "--no-recreate", "--wait",
                  "--wait-timeout", "120", "postgres")
    archive_dir = Path(stack.env["CSH_BACKEND_BACKUP_DIR"])

    stack.sql("CREATE TABLE public.initialization_probe (value text)")
    rejected = stack.manage("up", capture_output=True, check=False)
    assert rejected.returncode and "existing database requires its matching object backup" in rejected.stderr
    assert stack.sql("SELECT to_regclass('public.initialization_probe') IS NOT NULL") == "t"
    stack.sql("DROP TABLE public.initialization_probe")

    store = ("run", "--rm", "--no-deps", "-T", "objects-archive")
    marker = "/data/filerldb2/compose-check"
    stack.compose(*store, "sh", "-ec", 'printf interrupted > "$1"', "probe", marker)
    rejected = stack.manage("up", capture_output=True, check=False)
    assert rejected.returncode and "Object backup must contain" in rejected.stderr
    assert stack.compose(*store, "cat", marker, capture_output=True).stdout == "interrupted"
    assert not list(archive_dir.iterdir())
    stack.compose(*store, "rm", marker)
    stack.compose("stop", "postgres")

    stack.manage("up")
    archive, = archive_dir.iterdir()
    manifest = json.loads((archive / "manifest.json").read_text())
    assert set(manifest["sha256"]) == {"postgres.dump"}


def remove_test_volume(stack, key):
    stack.compose("down")
    config = json.loads(stack.compose("config", "--format", "json", capture_output=True).stdout)
    volume = config["volumes"][key]["name"]
    assert volume == f"{stack.env['COMPOSE_PROJECT_NAME']}_{key}"
    subprocess.run(["docker", "volume", "rm", volume], env=stack.env, check=True)


def exercise(source, restored):
    fresh = source.manage("update", capture_output=True, check=False)
    assert fresh.returncode and "Start this project with up first" in fresh.stderr
    assert not source.compose("volumes", "--quiet", capture_output=True).stdout.strip()
    check_interrupted_start(source)
    marker = uuid4().hex
    source.sql("CREATE TABLE public.restore_check (value text PRIMARY KEY);"
               f"INSERT INTO public.restore_check VALUES ('{marker}');")
    assert object_request(source, "PUT", marker, conditional=True)[0] == 200
    assert object_request(source, "PUT", "replacement", conditional=True)[0] == 412
    assert object_request(source, "PUT", "replacement")[0] == 403
    assert object_request(source, "GET") == (200, marker)

    before = bootstrap_start_times(source)
    archive = Path(source.manage("backup", stdout=subprocess.PIPE).stdout.strip())
    assert bootstrap_start_times(source) == before
    manifest = json.loads((archive / "manifest.json").read_text())
    assert manifest["version"] == 2 and manifest["profile"] == "base"
    assert set(manifest["sha256"]) == {"postgres.dump", "objects.tar.gz"}
    assert_recovered(source, marker, marker)
    restored.env["CSH_BACKEND_SECRETS_DIR"] = source.env["CSH_BACKEND_SECRETS_DIR"]
    wrong_mode = Stack(archive.parent / "production", delivery=True, production=True)
    wrong_mode.env["CSH_BACKEND_SECRETS_DIR"] = source.env["CSH_BACKEND_SECRETS_DIR"]
    rejected = wrong_mode.manage("restore", str(archive), capture_output=True, check=False)
    assert rejected.returncode and "original managed profile" in rejected.stderr
    assert not wrong_mode.compose("volumes", "--quiet", capture_output=True).stdout.strip()
    restored.manage("restore", str(archive))
    assert object_request(restored, "GET", signer=True) == (200, marker)
    assert object_request(restored, "PUT", "replacement", conditional=True)[0] == 412
    # A second restore must preserve writes made after the checkpoint.
    newer = uuid4().hex
    assert restored.sql(f"UPDATE public.restore_check SET value='{newer}' "
                        f"WHERE value='{marker}' RETURNING value") == newer
    collision = restored.manage("restore", str(archive), capture_output=True, check=False)
    assert collision.returncode and "fresh PostgreSQL and object volumes" in collision.stderr
    assert_recovered(restored, newer, marker)

    # Each surviving volume belongs to a previously working pair. Neither a
    # fresh database nor a database-only backup can recover these private bytes.
    remove_test_volume(source, "pgdata")
    source.delivery = False
    try:
        rejected = source.manage("up", capture_output=True, check=False)
    finally:
        source.delivery = True
    assert rejected.returncode and "matching PostgreSQL volume" in rejected.stderr
    assert not source.compose("ps", "--all", "--quiet", capture_output=True).stdout.strip()

    remove_test_volume(restored, "objects")
    restored.delivery = False
    try:
        restored.compose("up", "--no-deps", "--no-build", "--wait", "postgres")
        rejected = restored.manage("backup", capture_output=True, check=False)
        assert rejected.returncode and "matching object volume" in rejected.stderr
        assert not Path(restored.env["CSH_BACKEND_BACKUP_DIR"]).exists()
    finally:
        restored.delivery = True
    rejected = restored.manage("up", capture_output=True, check=False)
    assert rejected.returncode and "matching object volume" in rejected.stderr
    assert restored.sql("SELECT value FROM public.restore_check") == newer
    assert not restored.compose("ps", "--all", "--quiet", "objects-store", capture_output=True).stdout.strip()


def main():
    with tempfile.TemporaryDirectory(prefix="csh-delivery-check-") as tmp:
        stacks = [Stack(Path(tmp) / name, delivery=True) for name in ("source", "restore")]
        try:
            check_signer_settings(stacks[0], Path(tmp))
            exercise(*stacks)
        finally:
            for stack in stacks:
                stack.cleanup()
    print("Private delivery startup, conditional writes, coordinated backup and fresh restore passed.")


if __name__ == "__main__":
    main()
