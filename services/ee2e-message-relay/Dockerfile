FROM rust:1-bookworm AS build
RUN apt-get update \
    && apt-get install -y --no-install-recommends libpq-dev pkg-config \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY src ./src
COPY migrations ./migrations
RUN cargo build --release --locked --bin ee2e-message-relay --features server

FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends libpq5 \
    && rm -rf /var/lib/apt/lists/*
COPY --from=build /src/target/release/ee2e-message-relay /usr/local/bin/ee2e-message-relay
ENV RELAY_ADDR=0.0.0.0:7400
ENV RELAY_HTTP_ADDR=0.0.0.0:7405
ENV RELAY_CA_CERT_PATH=/var/lib/relay/ca.crt
ENV RELAY_CA_KEY_PATH=/var/lib/relay/ca.key
EXPOSE 7400
EXPOSE 7405
CMD ["ee2e-message-relay"]
