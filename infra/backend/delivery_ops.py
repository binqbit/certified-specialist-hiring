"""Local signing credentials and consistent recovery sets for the single-node store."""

import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import secrets
import shutil
import subprocess
import tarfile
import tempfile


def public_key(seed):
    # RFC 8410 PKCS#8 / SubjectPublicKeyInfo encodings for a raw Ed25519 key.
    der = bytes.fromhex("302e020100300506032b657004220420" + seed)
    result = subprocess.run(["openssl", "pkey", "-inform", "DER", "-pubout", "-outform", "DER"],
                            input=der, capture_output=True, check=True).stdout
    prefix = bytes.fromhex("302a300506032b6570032100")
    if len(result) != len(prefix) + 32 or not result.startswith(prefix):
        raise ValueError("Unexpected Ed25519 public key encoding")
    return result[len(prefix):].hex()


def identities(directory):
    def read(role, field):
        return (directory / f"s3_{role}_{field}").read_text().strip()

    return {"identities": [{
        "name": role,
        "credentials": [{"accessKey": read(role, "id"), "secretKey": read(role, "secret")}],
        "actions": [action + ":csh-delivery/work/*" for action in actions],
    } for role, actions in (("api", ["Read", "Write"]), ("signer", ["Read"]))]}


def credentials(directory, create, configured_key=None):
    dest = directory / "delivery"
    names = ("s3_api_id", "s3_api_secret", "s3_signer_id",
             "s3_signer_secret", "delivery_password", "delivery_seed")
    anchor = directory / "delivery_public_key"
    if not dest.exists() and anchor.exists():
        raise SystemExit(f"Restore the delivery credentials paired with {anchor}")
    if create and not dest.exists():
        with tempfile.TemporaryDirectory(dir=directory) as tmp:
            staged = Path(tmp) / "delivery"
            staged.mkdir(mode=0o700)
            for name in names:
                path = staged / name
                value = secrets.token_hex(12) if name.endswith("_id") else secrets.token_hex(32)
                path.write_text(value + "\n", encoding="ascii")
                path.chmod(0o444)
            config = staged / "s3_identities"
            config.write_text(json.dumps(identities(staged)) + "\n", encoding="ascii")
            config.chmod(0o444)
            try:
                staged.rename(dest)
            except OSError:
                if not dest.is_dir():
                    raise
    if not dest.is_dir() or dest.is_symlink() or dest.stat().st_mode & 0o077:
        raise SystemExit(f"Expected a private delivery credential directory at {dest}")
    for name in names:
        path = dest / name
        if path.is_symlink() or not path.is_file():
            raise SystemExit(f"Restore missing delivery credential {path} from your backup")
        value = path.read_text(encoding="ascii").strip()
        if name.endswith("_id"):
            valid = len(value) == 24
            digits = value
        else:
            valid = len(value) == 64
            digits = value
        if not valid or any(c not in "0123456789abcdef" for c in digits):
            raise SystemExit(f"Invalid delivery credential at {path}")
    config = dest / "s3_identities"
    if config.is_symlink() or json.loads(config.read_text()) != identities(dest):
        raise SystemExit(f"Restore matching static S3 identities at {config}")
    key = public_key((dest / "delivery_seed").read_text().strip())
    if not anchor.exists():
        with tempfile.NamedTemporaryFile(dir=directory, mode="w", encoding="ascii") as marker:
            marker.write(key + "\n")
            marker.flush()
            try:
                os.link(marker.name, anchor)
            except FileExistsError:
                pass
    if anchor.is_symlink() or anchor.read_text().strip() != key:
        raise SystemExit(f"Delivery key does not match the original key recorded at {anchor}")
    if configured_key and configured_key != key:
        raise SystemExit("Configured CSH_DELIVERY_PUBLIC_KEY differs from the saved delivery seed")
    return key


def digest(path):
    with path.open("rb") as source:
        return hashlib.file_digest(source, "sha256").hexdigest()


class PristineObjectVolume(ValueError):
    """Only the empty filer directory shipped in the storage image is present."""


def empty_database_dump(compose, path):
    # pg_restore omits its internal format entries from the selected TOC.
    # A pristine initdb dump has only comment lines. Even an ACL or one empty
    # application table produces an entry, requiring a complete object archive.
    with path.open("rb") as stream:
        listing = compose("exec", "-T", "postgres", "pg_restore", "--list",
                          stdin=stream, stdout=subprocess.PIPE).stdout
    _, header, entries = listing.partition(b"; Selected TOC Entries:\n")
    return bool(header) and all(line.startswith(b";") or not line.strip() for line in entries.splitlines())


def archive(compose, dest, database_backup, has_objects, profile):
    dest.mkdir(mode=0o700, parents=True, exist_ok=True)
    # Publish the manifest and both archives as a single directory rename.
    staged = Path(tempfile.mkdtemp(prefix=".partial-", dir=dest))
    try:
        db = database_backup(staged)
        db.rename(staged / "postgres.dump")
        files = ["postgres.dump"]
        if has_objects:
            obj = staged / "objects.tar.gz"
            with obj.open("xb") as output:
                compose("run", "--rm", "--no-deps", "-T", "objects-archive", stdout=output)
            try:
                validate_tar(obj)
            except PristineObjectVolume:
                if not empty_database_dump(compose, staged / "postgres.dump"):
                    raise
                obj.unlink()
            else:
                files.append(obj.name)
        manifest = {"version": 2, "profile": profile,
                    "delivery_public_key": os.environ["CSH_DELIVERY_PUBLIC_KEY"],
                    "sha256": {name: digest(staged / name) for name in files}}
        (staged / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
        # Each file and its directory entry must be durable before reporting a backup.
        for path in [*staged.iterdir(), staged]:
            fd = os.open(path, os.O_RDONLY)
            try:
                os.fsync(fd)
            finally:
                os.close(fd)
        ready = dest / (db.stem + "-delivery")
        staged.rename(ready)
        fd = os.open(dest, os.O_RDONLY)
        try:
            os.fsync(fd)
        finally:
            os.close(fd)
        print(ready, flush=True)
        return ready
    finally:
        if staged.exists():
            shutil.rmtree(staged)


def validate_tar(path):
    # byte-for-byte hashes and gzip CRC cover the complete stream. Restore only
    # simple data files and directories below the fresh unprivileged volume.
    subprocess.run(["gzip", "-t", path], check=True)
    has_filer = False
    has_options = False
    pristine = True
    with tarfile.open(path, "r|gz") as tar:
        for item in tar:
            name = PurePosixPath(item.name)
            if name.is_absolute() or ".." in name.parts or not (item.isfile() or item.isdir()):
                raise ValueError("Unexpected entry in object backup")
            if name.parts == ("filerldb2",) and item.isdir():
                has_filer = True
            if name.parts == ("mini.options",) and item.isfile():
                has_options = True
            pristine = pristine and item.isdir() and name.parts in ((), ("filerldb2",))
    if pristine and has_filer:
        raise PristineObjectVolume("Object volume contains only the pristine filer directory. "
                                   "An existing database requires its matching object backup.")
    if not (has_filer and has_options):
        raise ValueError("Object backup must contain both filer metadata and the retained store")


def verified_set(directory, profile):
    manifest = json.loads((directory / "manifest.json").read_text())
    files = manifest["sha256"]
    if manifest["version"] not in (1, 2) or set(files) not in ({"postgres.dump"}, {"postgres.dump", "objects.tar.gz"}):
        raise ValueError("Unsupported recovery manifest")
    if manifest["version"] == 2:
        original = manifest.get("profile")
        if original not in ("base", "production"):
            raise ValueError("Unknown archive profile")
        if original != profile:
            raise ValueError(f"Restore this archive using its original managed profile ({original})")
    if manifest["delivery_public_key"] != os.environ["CSH_DELIVERY_PUBLIC_KEY"]:
        raise ValueError("Restore the original delivery credentials before restoring this archive")
    for name, expected in files.items():
        if digest(directory / name) != expected:
            raise ValueError(f"Checksum differs for {name}")
    if "objects.tar.gz" in files:
        validate_tar(directory / "objects.tar.gz")
    return files
