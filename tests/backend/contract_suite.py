"""Run the offline suites against the Wasm and frontend artifacts in the test image."""

from pathlib import Path
import subprocess
import tempfile

from delivery_storage import check_storage
from hiring_replay import replay
from rust_tests import run_ignored_backend_test


def main():
    # The image builds this package last. Run all its scenarios together before
    # switching Cargo back to the feature set of the rest of the workspace.
    subprocess.run(["cargo", "test", "--offline", "--locked", "-p", "backend", "--lib"], check=True)
    run_ignored_backend_test("booking::tests::agreed_workspace_quote_funds_the_real_contract_once")
    weed = Path("/usr/local/bin/weed")
    check_storage(weed, wasm=True)
    with tempfile.TemporaryDirectory(prefix="csh-hiring-receipts-") as output:
        replay(weed, Path(output))
    subprocess.run(["cargo", "test", "--offline", "--locked", "--workspace", "--exclude", "backend",
                    "--", "--include-ignored"], check=True)
    subprocess.run(["npm", "--prefix", "packages/booking-wallet", "test"], check=True)
    subprocess.run(["node", "--test", "crates/marketplace-chain/catalog/recommendations.test.mjs"], check=True)


if __name__ == "__main__":
    main()
