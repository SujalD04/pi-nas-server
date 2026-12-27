# Multi-stage Dockerfile optimized for Raspberry Pi (arm64 / armv7 / amd64)
FROM rust:slim-bookworm AS builder

WORKDIR /app

# Cap concurrent rustc jobs to keep memory and heat modest if built on a Pi
ENV CARGO_BUILD_JOBS=2

# Copy manifest first to cache dependencies across code edits
COPY Cargo.toml ./
RUN mkdir -p src && echo "fn main() {}" > src/main.rs && echo "" > src/lib.rs
RUN cargo build --release && rm -rf src

# Copy real source and force Cargo to rebuild our crate
COPY src ./src
RUN rm -rf target/release/pi-nas-server target/release/deps/pi_nas_server* target/release/.fingerprint/pi-nas-server* \
    && touch src/main.rs src/lib.rs \
    && cargo build --release

# Minimal runtime image
FROM debian:bookworm-slim AS runtime

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/*

COPY --from=builder /app/target/release/pi-nas-server /usr/local/bin/pi-nas-server

RUN mkdir -p /data

ENV BIND_HOST=0.0.0.0 \
    PORT=8080 \
    STORAGE_DIR=/data \
    MAX_UPLOAD_MB=10240 \
    ALLOW_CORS=true \
    RUST_LOG=info

EXPOSE 8080

HEALTHCHECK --interval=30s --timeout=5s --start-period=5s --retries=3 \
    CMD curl -fsS http://127.0.0.1:${PORT}/api/health || exit 1

ENTRYPOINT ["/usr/local/bin/pi-nas-server"]
