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
# Unprivileged user with a fixed numeric id, so Kubernetes can verify runAsNonRoot and
# a mounted volume can be given to the same uid/gid. The binary and web/ stay root-owned
# (read-only for the app); only $DATA_DIR is written.
ARG APP_UID=10001
ARG APP_GID=10001
RUN groupadd --system --gid "${APP_GID}" trailgraph \
    && useradd --system --uid "${APP_UID}" --gid "${APP_GID}" --home-dir /data --no-create-home \
       --shell /usr/sbin/nologin trailgraph \
    && install -d -o "${APP_UID}" -g "${APP_GID}" -m 0750 /data
WORKDIR /app
COPY --from=builder /app/target/release/trailgraph /app/trailgraph
COPY --from=builder /app/web /app/web
# The maps a demo starts with (`TRAILGRAPH_DEMO=1`, see `src/server/demo.rs`); unused otherwise.
COPY demo/trailgraph-20261211-1333.rl /app/demo/trailgraph-20261211-1333.rl
# Two malloc arenas: a .rl import or export then returns most of its memory to the system
# instead of keeping one arena per worker thread at its peak.
ENV MALLOC_ARENA_MAX=2
ENV PORT=8080
ENV DATA_DIR=/data
EXPOSE 8080
VOLUME ["/data"]
USER 10001:10001
CMD ["/app/trailgraph"]
