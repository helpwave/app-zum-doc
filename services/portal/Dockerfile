FROM rust:1-bookworm AS build
WORKDIR /src
COPY ee2e-message-relay /src/ee2e-message-relay
COPY portal /src/portal
WORKDIR /src/portal
RUN cargo build --release --locked --bin portal

FROM debian:bookworm-slim
COPY --from=build /src/portal/target/release/portal /usr/local/bin/portal
ENV PORTAL_ADDR=0.0.0.0:7401
EXPOSE 7401
CMD ["portal"]
