"""Run the offline suites against the Wasm and frontend artifacts in the test image."""

from pathlib import Path
import subprocess
import tempfile

from delivery_storage import check_access, private_store
from hiring_replay import replay
from rust_tests import FUNDING, run_ignored_backend_test


def main():
    run_ignored_backend_test(FUNDING)
    with tempfile.TemporaryDirectory(prefix="csh-contract-store-") as tmp:
        root = Path(tmp)
        with private_store(Path("/usr/local/bin/weed"), root) as (keys, endpoint):
            check_access(root, keys, endpoint, wasm=True)
            replay(root / "receipts", keys, endpoint)
    subprocess.run(["cargo", "test", "--offline", "--locked", "--workspace", "--exclude", "backend",
                    "--", "--include-ignored"], check=True)
    subprocess.run(["npm", "--prefix", "packages/booking-wallet", "test"], check=True)
    subprocess.run(["node", "--test", "crates/marketplace-chain/catalog/recommendations.test.mjs"], check=True)


if __name__ == "__main__":
    main()
