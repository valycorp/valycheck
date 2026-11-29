---
id: TASK-0053
title: 'Docker image'
status: Done
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-29 15:08'
labels:
  - phase-6
  - ops
dependencies:
  - TASK-0027
parent_task_id: 'TASK-0007'
modified_files: []
priority: medium
ordinal: 1000
dedup_key: 'plan-p6-docker'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Multi-stage build, static-ish or distroless runtime, non-root, `/data` volume, healthcheck on /healthz, ping permissions documented (ping_group_range or CAP_NET_RAW). CI builds it; publishing to GHCR decided separately.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Image builds in CI and the container serves /healthz
- [x] #2 Trivy scan (`ops sec`) clean

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Dockerfile on debian:trixie-slim (not distroless: the HEALTHCHECK uses bash /dev/tcp, TLS needs ca-certificates), uid 10001, /data volume, VALYCHECK_LISTEN=0.0.0.0:3001. Builder rust:1.100.0-slim-trixie (= mise.toml pin) with BuildKit cache mounts; both bases pinned by digest, bump together with mise.toml's rust. CI: .github/workflows/docker.yml builds with docker/build-push-action (no push, gha layer cache), runs the image, waits for Docker's healthcheck and curls /healthz. ops sec (fs + Dockerfile misconfig) clean; a local trivy image scan (HIGH/CRITICAL, fixed only) is clean thanks to apt-get upgrade, but Debian has unfixed HIGHs, so no image scan gate was added. Ping: relies on ping_group_range (default in Docker/Podman); --cap-add NET_RAW does not help a non-root process. Publishing to GHCR is out of scope and undecided.
<!-- SECTION:NOTES:END -->
