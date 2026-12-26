FROM rust:1.94.0-bookworm@sha256:365468470075493dc4583f47387001854321c5a8583ea9604b297e67f01c5a4f AS build
WORKDIR /build
COPY Cargo.toml Cargo.lock ./
COPY config config
COPY crates crates
COPY fixtures/product-starters fixtures/product-starters
COPY fixtures/creator-handoff fixtures/creator-handoff
RUN cargo build --locked -p factorium-pilot --release

FROM debian:bookworm-slim@sha256:8fc23199a66929a35c183c2592c022cd5a99f07fd512fc0e1b9cee4b7329fe2c
COPY --from=build /build/target/release/factorium-pilot /usr/local/bin/
COPY apps/console/dist/products.js apps/console/dist/products.css /opt/factorium/
USER 65532:65532
EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/factorium-pilot"]
CMD ["serve"]
