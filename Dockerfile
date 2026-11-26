FROM node:24.22.3-bookworm-slim@sha256:dc26ae92c9fb15cf6b1d63e20f0944b2efe0f115b20e00be48fb23fceb061c54 AS wallet-deps
WORKDIR /workspace/packages/booking-wallet
COPY packages/booking-wallet/package.json packages/booking-wallet/package-lock.json ./
RUN npm ci --no-audit --no-fund

FROM rust:1.99.1-bookworm@sha256:e6f2cff35d0f309acf8433b4f05878ed77092602c5065cc81801177da0bb3a9c AS contract-tests
WORKDIR /workspace
COPY rust-toolchain.toml ./
RUN rustup target add wasm32v1-none

# Concordium publishes a prebuilt Linux CLI for amd64. Build the locked
# release from source on other architectures.
RUN set -eu; \
    if [ "$(dpkg --print-architecture)" = amd64 ]; then \
        curl -fsSL --retry 3 -o /usr/local/bin/cargo-concordium \
            https://github.com/Concordium/concordium-smart-contract-tools/releases/download/releases/cargo-concordium/5.0.0/cargo-concordium-x86_64-unknown-linux-gnu; \
        echo '2c35679ba33023a838feaca05d41e6fce8dcb6d7ca48ed7c60a283f832fa94ab  /usr/local/bin/cargo-concordium' | sha256sum -c -; \
        chmod 0755 /usr/local/bin/cargo-concordium; \
    else \
        apt-get update; \
        apt-get install -y --no-install-recommends cmake; \
        rm -rf /var/lib/apt/lists/*; \
        cargo install --locked --version 5.0.0 cargo-concordium; \
    fi

COPY --from=wallet-deps /usr/local/bin/node /usr/local/bin/node
COPY --from=wallet-deps /usr/local/lib/node_modules/npm /usr/local/lib/node_modules/npm
RUN ln -s /usr/local/lib/node_modules/npm/bin/npm-cli.js /usr/local/bin/npm

# Keep the offline test image small and its build within desktop Docker memory limits.
ENV CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=4
COPY Cargo.toml Cargo.lock ./
COPY apps/backend/ apps/backend/
COPY apps/web/site/routes.json apps/web/site/
COPY apps/web/src/work/schemas.json apps/web/src/work/
COPY apps/web/src/registry/schemas.json apps/web/src/registry/
COPY crates/ crates/
COPY contracts/ contracts/
COPY services/ services/
COPY tests/fixtures/ tests/fixtures/
RUN echo 'dc66a89dff11d9335e85fa3c2788dcbca843e26a99a4aa13065c765422c3264f  tests/fixtures/cis4/credential-registry.wasm.v1' | sha256sum -c - && \
    mkdir -p target/concordium && \
    for contract in audit marketplace; do \
        (cd "contracts/$contract" && cargo concordium build --skip-wasm-opt \
            --out "../../target/concordium/$contract.wasm.v1" \
            --schema-out "../../target/concordium/$contract.schema.bin" -- --locked) || exit 1; \
    done && \
    cargo test --locked --workspace --exclude backend --no-run && \
    cargo test --locked -p backend --lib --no-run

COPY packages/booking-wallet/ packages/booking-wallet/
COPY --from=wallet-deps /workspace/packages/booking-wallet/node_modules packages/booking-wallet/node_modules
RUN npm --prefix packages/booking-wallet run build
ENV CARGO_NET_OFFLINE=true
CMD ["sh", "-ec", "cargo test --offline --locked --workspace --exclude backend -- --include-ignored && cargo test --offline --locked -p backend --lib && cargo test --offline --locked -p backend --lib agreed_workspace_quote_funds_the_real_contract_once -- --ignored && npm --prefix packages/booking-wallet test && node --test crates/marketplace-chain/catalog/recommendations.test.mjs"]
