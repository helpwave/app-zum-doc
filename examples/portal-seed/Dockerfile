FROM rust:1-bookworm AS build
RUN apt-get update \
    && apt-get install -y --no-install-recommends libpq-dev pkg-config \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY services/ee2e-message-relay /src/services/ee2e-message-relay
COPY services/inbox-server /src/services/inbox-server
COPY services/portal /src/services/portal
COPY examples/portal-seed /src/examples/portal-seed
WORKDIR /src/examples/portal-seed
RUN cargo build --release --locked --bin portal-seed

FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends libpq5 \
    && rm -rf /var/lib/apt/lists/*
COPY --from=build /src/examples/portal-seed/target/release/portal-seed /usr/local/bin/portal-seed
COPY examples/portal-seed/seed.json /seed.json
COPY examples/portal-seed/seed-2.json /seed-2.json
COPY examples/portal-seed/seed-3.json /seed-3.json
COPY examples/portal-seed/seed.sh /seed.sh
RUN chmod +x /seed.sh
ENV SEED_PATH=/seed.json
ENTRYPOINT ["/seed.sh"]
