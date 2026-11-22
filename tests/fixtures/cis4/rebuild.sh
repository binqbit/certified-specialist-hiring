#!/usr/bin/env bash
set -euo pipefail

fixture_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
revision=a760ba0d5a127bf4dec50698ef3974a406ba6ca5
source_url="https://raw.githubusercontent.com/Concordium/concordium-rust-smart-contracts/$revision/examples/credential-registry"
export RUSTUP_TOOLCHAIN=1.99.1
cargo_path="$(rustup which cargo)"
export PATH="$(dirname -- "$cargo_path"):$PATH"
# Preserve the Cargo registry prefix embedded in the fixture's panic locations.
export CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}"
mkdir -p -- "$CARGO_HOME"
CARGO_HOME="$(cd -- "$CARGO_HOME" && pwd -P)"
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$CARGO_HOME/registry=/home/binqbit/.cargo/registry"

if [[ "$(cargo concordium --version)" != "cargo-concordium 5.0.0" ]]; then
    printf '%s\n' 'The fixture was built with cargo-concordium 5.0.0.' >&2
    exit 1
fi

build_dir="$(mktemp -d)"
trap 'rm -rf -- "$build_dir"' EXIT
mkdir -- "$build_dir/src"
cp -- "$fixture_dir/Cargo.toml.in" "$build_dir/Cargo.toml"
cp -- "$fixture_dir/Cargo.lock" "$build_dir/Cargo.lock"
cd -- "$build_dir"

curl --fail --silent --show-error --location --retry 2 "$source_url/src/lib.rs" -o src/lib.rs
curl --fail --silent --show-error --location --retry 2 "$source_url/README.md" -o README.md
sha256sum --check <<'EOF'
341c7f1649c8f48c993094e69d25cac146840e40495c5bf4fc5565c2e5b36297  src/lib.rs
23507785f29cd38a8f515e9e656e3b0f3dd23edeea191a701264ebdc830af477  README.md
EOF

cargo concordium build --skip-wasm-opt --out credential-registry.wasm.v1 -- --locked
cmp -- credential-registry.wasm.v1 "$fixture_dir/credential-registry.wasm.v1"
sha256sum credential-registry.wasm.v1
