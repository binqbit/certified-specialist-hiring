FROM postgres:18.7-bookworm@sha256:194e55feb2597b1465dbee81cc9fd8d204566cd2eb42c8d22fd6c931a38781b1 AS database
COPY --chmod=0555 infra/backend/postgres/bootstrap.sh /opt/csh/bootstrap.sh

FROM prom/prometheus:v3.16.0@sha256:e04987641b57704f408e31f6373ba4138ecf27cb4a165d24aabb6c38fddd0f06 AS monitoring
COPY --chmod=0444 infra/backend/monitoring/*.yml /etc/prometheus/
RUN promtool check config /etc/prometheus/prometheus.yml

FROM rust:1.99.1-bookworm@sha256:e6f2cff35d0f309acf8433b4f05878ed77092602c5065cc81801177da0bb3a9c AS build
WORKDIR /workspace
COPY Cargo.toml Cargo.lock ./
COPY contracts/ contracts/
COPY crates/ crates/
COPY services/ services/
COPY apps/backend/ apps/backend/
# The workspace release settings optimize for the size of the on-chain modules.
ENV CARGO_PROFILE_RELEASE_OPT_LEVEL=3 CARGO_PROFILE_RELEASE_LTO=thin CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    cargo build --locked --release -p backend --bins && \
    strip target/release/api target/release/worker

FROM debian:bookworm-20261104-slim@sha256:734a72b3d6142a71993b4bc580ca01d8ca687f77a2c422d96a961d3376b179bc AS backend
RUN apt-get update && \
    apt-get install -y --no-install-recommends ca-certificates curl && \
    rm -rf /var/lib/apt/lists/*
COPY --from=build --chmod=0555 /workspace/target/release/api /workspace/target/release/worker /usr/local/bin/
USER 65532:65532
CMD ["api"]
