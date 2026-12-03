# --- compilación ---
FROM rust:1-bookworm AS build
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
# Compila primero las dependencias para aprovechar la caché de capas
RUN mkdir src && echo 'fn main() {}' > src/main.rs && echo '' > src/lib.rs \
    && mkdir web && touch web/index.html && cargo build --release; \
    rm -rf src web
COPY src ./src
COPY web ./web
RUN touch src/main.rs src/lib.rs && cargo build --release

# --- imagen final ---
FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --no-create-home panel \
    && mkdir /data && chown panel /data
COPY --from=build /app/target/release/panel-tv /usr/local/bin/panel-tv
ENV PORT=8080 DATA_DIR=/data
VOLUME /data
EXPOSE 8080
USER panel
HEALTHCHECK --interval=30s --timeout=5s --start-period=10s CMD ["panel-tv", "healthcheck"]
CMD ["panel-tv"]
