# syntax=docker/dockerfile:1

FROM rust:1-bookworm AS builder
WORKDIR /src

COPY Cargo.toml Cargo.lock ./
COPY crates/day0-core ./crates/day0-core
COPY crates/day0-server ./crates/day0-server

# Stub sibling workspace members so Cargo resolves the workspace without GUI deps
COPY crates/day0-app/Cargo.toml ./crates/day0-app/Cargo.toml
COPY crates/day0-ffi/Cargo.toml ./crates/day0-ffi/Cargo.toml
RUN mkdir -p crates/day0-app/src crates/day0-ffi/src \
    && printf 'fn main() {}\n' > crates/day0-app/src/main.rs \
    && printf '\n' > crates/day0-ffi/src/lib.rs

RUN cargo build --release --locked -p day0-server

FROM debian:bookworm-slim AS runtime
RUN apt-get update \
    && apt-get install -y --no-install-recommends curl \
    && rm -rf /var/lib/apt/lists/* \
    && groupadd --system --gid 10001 day0 \
    && useradd --system --uid 10001 --gid 10001 --home /data --shell /usr/sbin/nologin day0 \
    && mkdir -p /data \
    && chown -R day0:day0 /data

COPY --from=builder /src/target/release/day0-server /usr/local/bin/day0-server

ENV DAY0_HOST=0.0.0.0 \
    DAY0_PORT=8780 \
    DAY0_DATA_DIR=/data

EXPOSE 8780
VOLUME ["/data"]

USER day0

HEALTHCHECK --interval=30s --timeout=5s --start-period=5s --retries=3 \
    CMD curl -fsS "http://127.0.0.1:${DAY0_PORT:-8780}/api/health" || exit 1

ENTRYPOINT ["day0-server"]
