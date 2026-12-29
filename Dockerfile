# syntax=docker/dockerfile:1

# Stage 1: build the SvelteKit dashboard into static files.
FROM node:22-bookworm-slim AS web
WORKDIR /src/frontend/web
COPY frontend/web/package.json frontend/web/package-lock.json ./
RUN npm ci
COPY frontend/web/ ./
RUN npm run build

# Stage 2: build the Rust server and its admin tools with cached dependencies.
FROM rust:1-slim-bookworm AS chef
WORKDIR /src
ARG TARGETARCH
RUN set -eu; \
    case "${TARGETARCH:-}" in \
        amd64) \
            target="x86_64-unknown-linux-musl"; \
            sha256="aca691abfbfbbe00d482e0ed2249eec3091b65e96a0ce92947fb5b254d48b16d"; \
            ;; \
        arm64) \
            target="aarch64-unknown-linux-musl"; \
            sha256="cd59b90fce5fa84c4189648fec33404ec5491791eebdb812df5e7fca8336408d"; \
            ;; \
        *) \
            printf 'Unsupported TARGETARCH: %s\n' "${TARGETARCH:-unset}" >&2; \
            exit 1; \
            ;; \
    esac; \
    apt-get update; \
    DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends ca-certificates curl xz-utils; \
    rm -rf /var/lib/apt/lists/*; \
    tmpdir="$(mktemp -d)"; \
    archive="cargo-chef-${target}.tar.xz"; \
    curl -fsSL "https://github.com/LukeMathWalker/cargo-chef/releases/download/v0.1.78/${archive}" -o "${tmpdir}/${archive}"; \
    printf '%s  %s\n' "${sha256}" "${tmpdir}/${archive}" | sha256sum -c -; \
    tar -xJf "${tmpdir}/${archive}" -C "${tmpdir}"; \
    bin="$(find "${tmpdir}" -type f -name cargo-chef | head -n 1)"; \
    test -n "${bin}"; \
    install -m 0755 "${bin}" /usr/local/cargo/bin/cargo-chef; \
    rm -rf "${tmpdir}"; \
    cargo chef --version

FROM chef AS planner
COPY Cargo.toml Cargo.lock ./
COPY .cargo .cargo
COPY apps/server apps/server
COPY crates crates
COPY vendor vendor
RUN cargo chef prepare --recipe-path recipe.json

FROM chef AS server
# tokenizers (via gline-rs) builds esaxx-rs, which needs a C++ compiler.
RUN apt-get update \
 && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends g++ \
 && rm -rf /var/lib/apt/lists/*
# .cargo/config.toml points ORT_LIB_LOCATION at the stub so ort-sys never downloads ORT.
COPY .cargo .cargo
COPY crates/ner-engine/ort-stub crates/ner-engine/ort-stub
COPY vendor vendor
COPY --from=planner /src/recipe.json recipe.json
# Keep /src/target in the image layer so BuildKit type=gha,mode=max exports it.
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    cargo chef cook --release --locked -p server --bins --recipe-path recipe.json
COPY Cargo.toml Cargo.lock ./
COPY apps/server apps/server
COPY crates crates
# Shown by GET /api/system/version. Declared here so a new commit keeps the layers above cached.
ARG ROUTRIX_VERSION
ARG ROUTRIX_GIT_SHA
RUN --mount=type=cache,target=/usr/local/cargo/registry \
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
# MALLOC_ARENA_MAX=2 caps glibc malloc arenas so memory freed after a burst is reused
# instead of held per thread (about half the idle RSS). See docs/docker.md#memory.
ENV ROUTRIX_BIND=0.0.0.0:20127 \
    ROUTRIX_STATIC_DIR=/app/web \
    MALLOC_ARENA_MAX=2
EXPOSE 20127
VOLUME ["/data"]
ENTRYPOINT ["/app/server"]
CMD ["--auth-config", "/data/auth.json", "--data-dir", "/data/db", "--key-file", "/data/master.key"]
