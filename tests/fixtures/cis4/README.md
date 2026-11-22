# Concordium CIS-4 registry fixture

The marketplace integration tests locally initialize this compiled Concordium example registry and invoke its issuance, status, and revocation entrypoints. The fixture includes the V1 module header and embedded schema. The test runner loads the checked-in bytes.

The source is Concordium's [credential registry example](https://github.com/Concordium/concordium-rust-smart-contracts/tree/a760ba0d5a127bf4dec50698ef3974a406ba6ca5/examples/credential-registry) at revision `a760ba0d5a127bf4dec50698ef3974a406ba6ca5`, available under the [Mozilla Public License 2.0](LICENSE). The rebuild script fetches and verifies the source and its included documentation. The standalone manifest replaces the example's workspace dependencies with the matching published `concordium-std` 11.0.0 and `concordium-cis2` 7.0.1 releases. Its lockfile pins their transitive dependencies.

## Verify the fixture

Use Rust 1.99.1 with the `wasm32v1-none` target, cargo-concordium 5.0.0, Bash, curl, and sha256sum. From the repository root, run:

```sh
bash tests/fixtures/cis4/rebuild.sh
```

The script builds in a temporary directory and compares the rebuilt module byte for byte with `credential-registry.wasm.v1`. Rust embeds dependency source paths in panic locations, so the script maps the local Cargo registry path to the prefix recorded in the original binary. You can use the default Cargo home or set `CARGO_HOME` to a different directory. The fixture's SHA-256 is `dc66a89dff11d9335e85fa3c2788dcbca843e26a99a4aa13065c765422c3264f`.
