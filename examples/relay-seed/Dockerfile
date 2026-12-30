FROM rust:1-bookworm AS build
RUN apt-get update \
    && apt-get install -y --no-install-recommends libpq-dev pkg-config \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY services/ee2e-message-relay /src/services/ee2e-message-relay
COPY examples/relay-seed /src/examples/relay-seed
WORKDIR /src/examples/relay-seed
RUN cargo build --release --bin relay-seed

FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends libpq5 \
    && rm -rf /var/lib/apt/lists/*
COPY --from=build /src/examples/relay-seed/target/release/relay-seed /usr/local/bin/relay-seed
COPY examples/certificates/doctors-office/grant.json /grants/doctors-office.json
COPY examples/certificates/doctors-office-keller/grant.json /grants/doctors-office-keller.json
COPY examples/certificates/doctors-office-brandt/grant.json /grants/doctors-office-brandt.json
CMD ["relay-seed"]
