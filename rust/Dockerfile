# JiPay server image. Built by GitHub Actions (.github/workflows/images.yml) and
# published to public GHCR; the homelab host only pulls/runs it (never builds).
# Build context is the repo root: docker build -f rust/Dockerfile .
FROM rust:1-bookworm AS build
WORKDIR /src
COPY rust/Cargo.toml rust/Cargo.lock* ./
COPY rust/src ./src
RUN cargo build --release --locked 2>/dev/null || cargo build --release

FROM debian:bookworm-slim
RUN groupadd -g 1000 app && useradd -u 1000 -g 1000 -M -s /usr/sbin/nologin app \
 && apt-get update && apt-get install -y --no-install-recommends curl \
 && rm -rf /var/lib/apt/lists/*
COPY --from=build /src/target/release/split-server /usr/local/bin/split-server
COPY site /app/site
USER app
EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/split-server"]
