# syntax=docker/dockerfile:1
#
# Base images are pinned by digest; bump the tag and digest together. The Rust
# tag matches the toolchain mise.toml pins.

# `source` compiles the binary in the builder stage; `dist` copies a prebuilt one
# from dist-bin/ in the build context, which the release fills. BuildKit skips the
# stage not selected.
ARG BINARY=source

FROM rust:1.100.1-slim-trixie@sha256:ad7ede69a91f2774ba938f9beeb7971568f056854f269b7be7b27cfb4d72062e AS builder
WORKDIR /src
COPY . .
# target/ is a cache mount and not in the image, so the binary is copied out
# in the same step.
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --profile dist --locked --bin valycheck \
    && cp target/dist/valycheck /usr/local/bin/valycheck

FROM builder AS binary-source

FROM scratch AS binary-dist
COPY dist-bin/valycheck /usr/local/bin/valycheck

FROM binary-${BINARY} AS binary

# Debian slim rather than distroless: the HEALTHCHECK needs a shell (bash's
# /dev/tcp stands in for curl), and the HTTP checks and receivers verify TLS
# against the system roots, which ca-certificates provides.
FROM debian:trixie-slim@sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0
# The upgrade picks up Debian security fixes published after the pinned digest.
RUN apt-get update \
    && apt-get upgrade -y --no-install-recommends \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --user-group --home-dir /data --no-create-home valycheck \
    && mkdir /data \
    && chown valycheck:valycheck /data
COPY --from=binary /usr/local/bin/valycheck /usr/local/bin/valycheck
ENV VALYCHECK_DATA_DIR=/data \
    VALYCHECK_LISTEN=0.0.0.0:3001
VOLUME ["/data"]
EXPOSE 3001
USER 10001:10001
# The port is hardcoded; a container that changes VALYCHECK_LISTEN overrides
# the healthcheck too.
HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
    CMD ["bash", "-c", "exec 3<>/dev/tcp/127.0.0.1/3001 && printf 'GET /healthz HTTP/1.0\\r\\nHost: localhost\\r\\n\\r\\n' >&3 && read -r _ status _ <&3 && [ \"$status\" = 200 ]"]
ENTRYPOINT ["/usr/local/bin/valycheck"]
