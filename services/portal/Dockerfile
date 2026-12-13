FROM rust:1-bookworm AS build
RUN apt-get update \
    && apt-get install -y --no-install-recommends libpq-dev pkg-config \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY ee2e-message-relay /src/ee2e-message-relay
COPY inbox-server /src/inbox-server
COPY portal /src/portal
WORKDIR /src/portal
RUN cargo build --release --locked --bin portal

FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends libpq5 \
    && rm -rf /var/lib/apt/lists/*
COPY --from=build /src/portal/target/release/portal /usr/local/bin/portal
ENV PORTAL_ADDR=0.0.0.0:7401
EXPOSE 7401
CMD ["portal"]
