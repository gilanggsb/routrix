# syntax=docker/dockerfile:1

# Stage 1: build the SvelteKit dashboard into static files.
FROM node:22-bookworm-slim AS web
WORKDIR /src/frontend/web
COPY frontend/web/package.json frontend/web/package-lock.json ./
RUN npm ci
COPY frontend/web/ ./
RUN npm run build

# Stage 2: build the Rust server and its admin tools.
FROM rust:1-slim-bookworm AS server
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY apps/server apps/server
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked -p server --bins \
 && mkdir -p /out/data \
 && cp target/release/server target/release/provision_test_auth target/release/reset_password /out/ \
 && strip /out/server /out/provision_test_auth /out/reset_password

# Stage 3: runtime. No Node, no Rust toolchain, no shell.
FROM gcr.io/distroless/cc-debian12:nonroot
COPY --from=server /out/server /out/provision_test_auth /out/reset_password /app/
COPY --from=web /src/frontend/web/build /app/web
# Empty, nonroot-owned state dir so a named volume starts with the right owner.
COPY --from=server --chown=65532:65532 --chmod=700 /out/data /data
ENV ROUTRIX_BIND=0.0.0.0:20127 \
    ROUTRIX_STATIC_DIR=/app/web
EXPOSE 20127
VOLUME ["/data"]
ENTRYPOINT ["/app/server"]
CMD ["--auth-config", "/data/auth.json", "--data-dir", "/data/db", "--key-file", "/data/master.key"]
