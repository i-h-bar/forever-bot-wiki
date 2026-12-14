# syntax=docker/dockerfile:1
# Two images from one build: `--target bot` (wowbot) and `--target ingest` (wowbot-ingest).
# glibc on distroless/cc: aws-lc-rs needs a C toolchain, which is simplest on glibc.

FROM rust:1.100-bookworm AS chef
RUN cargo install cargo-chef --locked
WORKDIR /src

FROM chef AS planner
COPY . .
RUN cargo chef prepare --recipe-path recipe.json

FROM chef AS builder
COPY --from=planner /src/recipe.json recipe.json
RUN cargo chef cook --release --recipe-path recipe.json
COPY . .
RUN cargo build --release --locked -p wowbot -p wowbot-ingest

FROM gcr.io/distroless/cc-debian12:nonroot AS bot
LABEL org.opencontainers.image.source="https://github.com/i-h-bar/forever-bot-wiki" \
      org.opencontainers.image.licenses="GPL-3.0-only" \
      org.opencontainers.image.description="wowbot: Discord bot for WoW Forever Wowhead links"
COPY --from=builder /src/target/release/wowbot /wowbot
USER nonroot:nonroot
ENTRYPOINT ["/wowbot"]

FROM gcr.io/distroless/cc-debian12:nonroot AS ingest
LABEL org.opencontainers.image.source="https://github.com/i-h-bar/forever-bot-wiki" \
      org.opencontainers.image.licenses="GPL-3.0-only" \
      org.opencontainers.image.description="wowbot-ingest: catalog ingest for wowbot"
COPY --from=builder /src/target/release/wowbot-ingest /wowbot-ingest
USER nonroot:nonroot
ENTRYPOINT ["/wowbot-ingest"]
