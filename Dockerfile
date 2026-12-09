# TrailGraph — multi-stage image of the web version (server + web/), for Fly.io and GHCR.
# relate 1.5 needs Rust 1.99+, so the builder follows the current stable toolchain.
FROM rust:1-bookworm AS builder
WORKDIR /app

COPY Cargo.toml Cargo.lock ./
COPY src ./src
COPY web ./web
RUN cargo build --release --locked --bin trailgraph

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY --from=builder /app/target/release/trailgraph /app/trailgraph
COPY --from=builder /app/web /app/web
ENV PORT=8080
ENV DATA_DIR=/data
EXPOSE 8080
VOLUME ["/data"]
CMD ["/app/trailgraph"]
