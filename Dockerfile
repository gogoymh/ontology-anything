# syntax=docker/dockerfile:1
FROM rust:1-bookworm AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock build.rs ./
COPY proto proto
COPY src src
COPY crates crates
COPY skills skills
COPY bench bench
RUN cargo build --locked --release --bin ontology-anything

FROM debian:bookworm-slim
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates ffmpeg \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --system --uid 10001 ontology
COPY --from=build /src/target/release/ontology-anything /usr/local/bin/ontology-anything
USER ontology
ENV ONTOLOGY_HTTP_ADDR=0.0.0.0:8080 ONTOLOGY_GRPC_ADDR=0.0.0.0:50051
EXPOSE 8080 50051
ENTRYPOINT ["ontology-anything"]
CMD ["serve"]
