"""Select the backend integration tests that need a database or offline Wasm fixtures."""

from pathlib import Path
import subprocess


FUNDING = "booking::tests::agreed_workspace_quote_funds_the_real_contract_once"
PRIVATE_DELIVERY = "booking::work::signing::tests::downloadable_object_starts_review_and_enables_withdrawal"
HIRING_REPLAY = "booking::work::signing::rehearsal::replay_agreed_proposals_to_withdrawal"


def _run_ignored_backend_tests(filters, env=None):
    result = subprocess.run(
        ["cargo", "test", "--locked", "-p", "backend", "--lib", "--", "--ignored", "--exact",
         "--test-threads=1", "--format", "pretty", *filters],
        cwd=Path(__file__).resolve().parents[2], env=env, text=True, stdout=subprocess.PIPE,
    )
    print(result.stdout, end="", flush=True)
    result.check_returncode()
    return {line.removeprefix("test ").removesuffix(" ... ok") for line in result.stdout.splitlines()
            if line.startswith("test ") and line.endswith(" ... ok")}


def run_ignored_backend_test(name, env=None):
    if _run_ignored_backend_tests([name], env) != {name}:
        raise RuntimeError(f"Expected the named Rust test to run: {name}")


def run_postgres_tests(env):
    # Every ignored backend test runs here unless the offline suite supplies its fixture.
    if not _run_ignored_backend_tests(["--skip", FUNDING, "--skip", PRIVATE_DELIVERY, "--skip", HIRING_REPLAY], env):
        raise RuntimeError("Expected PostgreSQL integration tests to run")
