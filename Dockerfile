# syntax=docker/dockerfile:1
#
# valycheck's container image: the release binary on Debian slim, run as a
# non-root user, with its SQLite file in the /data volume. README.md, "Running
# with Docker", covers running it and ping permissions.
#
# Base images are pinned by digest; bump the tag and digest together. The Rust
# tag matches the toolchain mise.toml pins.

FROM rust:1.100.0-slim-trixie@sha256:24516ae4487ab804e3db145c93f7240e58e225587ab9b7c62ea31a218727bf67 AS builder
WORKDIR /src
# .cargo/config.toml names sccache as the rustc wrapper; the image has none.
ENV RUSTC_WRAPPER=""
COPY . .
# The registry and target/ are BuildKit cache mounts, so a rebuild after a
# source change reuses the compiled dependencies. target/ is not in the image,
# so the binary is copied out in the same step.
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked --bin valycheck \
    && cp target/release/valycheck /usr/local/bin/valycheck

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
COPY --from=builder /usr/local/bin/valycheck /usr/local/bin/valycheck
ENV VALYCHECK_DATA_DIR=/data \
    VALYCHECK_LISTEN=0.0.0.0:3001
VOLUME ["/data"]
EXPOSE 3001
USER 10001:10001
# Up when /healthz answers 200. VALYCHECK_LISTEN is fixed to port 3001 here;
# a container that changes the port overrides the healthcheck too.
HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
    CMD ["bash", "-c", "exec 3<>/dev/tcp/127.0.0.1/3001 && printf 'GET /healthz HTTP/1.0\\r\\nHost: localhost\\r\\n\\r\\n' >&3 && read -r _ status _ <&3 && [ \"$status\" = 200 ]"]
ENTRYPOINT ["/usr/local/bin/valycheck"]
