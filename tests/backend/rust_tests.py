"""Run one Rust integration scenario and require its exact test to pass."""

from pathlib import Path
import subprocess


def run_ignored_backend_test(name, env=None):
    result = subprocess.run(
        ["cargo", "test", "--locked", "-p", "backend", "--lib", name, "--", "--exact", "--ignored",
         "--format", "pretty"],
        cwd=Path(__file__).resolve().parents[2], env=env, text=True, stdout=subprocess.PIPE,
    )
    print(result.stdout, end="", flush=True)
    result.check_returncode()
    if f"test {name} ... ok" not in result.stdout.splitlines():
        raise RuntimeError(f"Expected the named Rust test to run: {name}")
