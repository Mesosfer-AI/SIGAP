FROM rust:1-slim-bookworm AS builder

WORKDIR /app

COPY Cargo.toml Cargo.lock ./
RUN mkdir -p src \
    && printf 'fn main() {}\n' > src/main.rs \
    && cargo build --locked --release \
    && rm -rf src

COPY src ./src
COPY migrations ./migrations
# Refresh timestamps so Cargo rebuilds the real crate instead of reusing the dummy stub
RUN touch src/main.rs \
    && if [ -f src/lib.rs ]; then touch src/lib.rs; fi \
    && cargo build --locked --release --bin backend

FROM debian:bookworm-slim AS graphs
WORKDIR /graphs
COPY bundled-graphs/*.graph.json.gz ./
RUN gzip -d merapi.graph.json.gz semeru.graph.json.gz

FROM debian:bookworm-slim AS runtime

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && groupadd --system sigap \
    && useradd --system --gid sigap --home-dir /app --create-home --shell /usr/sbin/nologin sigap \
    && mkdir -p /app/data/packs \
    && chown -R sigap:sigap /app

WORKDIR /app

COPY --from=builder /app/target/release/backend /usr/local/bin/sigap-rute-bff
COPY --from=graphs /graphs/ /app/bundled-graphs/
ENV SIGAP_BUNDLED_GRAPH_DIR=/app/bundled-graphs

USER sigap

ENV BIND_ADDR=0.0.0.0:8080 SIGAP_ENV=production
EXPOSE 8080

ENTRYPOINT ["/usr/local/bin/sigap-rute-bff"]
