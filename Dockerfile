# syntax=docker/dockerfile:1

FROM node:26-slim AS frontend
WORKDIR /app/frontend
COPY frontend/package.json frontend/package-lock.json ./
RUN npm ci
COPY frontend/ ./
RUN npm run verify

FROM rust:1.100.1-slim-trixie AS backend
RUN apt-get update \
    && apt-get install -y --no-install-recommends musl-tools ca-certificates \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /app
RUN rustup target add "$(uname -m)-unknown-linux-musl"
COPY Cargo.toml Cargo.lock build.rs ./
COPY src ./src
COPY benches ./benches
COPY migrations ./migrations
COPY --from=frontend /app/frontend/dist ./frontend/dist
# The runtime image holds only a static binary and the CA roots.
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/app/target \
    target="$(uname -m)-unknown-linux-musl" \
    && cargo build --release --locked --target "$target" --bin lynx \
    && mkdir -p /rootfs/etc/ssl/certs \
    && cp "target/$target/release/lynx" /rootfs/lynx \
    && cp /etc/ssl/certs/ca-certificates.crt /rootfs/etc/ssl/certs/

FROM scratch
COPY --from=backend /rootfs /
USER 1000:1000
ENV SSL_CERT_FILE=/etc/ssl/certs/ca-certificates.crt \
    AUTH_MODE=none
EXPOSE 8080 3000
ENTRYPOINT ["/lynx"]
