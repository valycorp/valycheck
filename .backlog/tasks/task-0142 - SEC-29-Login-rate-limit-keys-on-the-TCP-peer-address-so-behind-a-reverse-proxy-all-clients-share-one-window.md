---
id: TASK-0142
title: 'SEC-29: Login rate limit keys on the TCP peer address, so behind a reverse proxy all clients share one window'
status: Done
assignee: []
created_date: '2026-12-01 19:50'
updated_date: '2026-12-01 22:22'
labels:
  - code-review-rust
  - security
dependencies: []
parent_task_id: 'TASK-0161'
modified_files:
  - crates/web/src/auth.rs
priority: low
ordinal: 1000
dedup_key: 'SEC-29:crates/web/src/auth.rs:ClientIp'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/web/src/auth.rs:228-241` (`ClientIp`), consumed by `crates/web/src/auth/limiter.rs`

**What**: `ClientIp` is the `ConnectInfo<SocketAddr>` peer. Running behind a reverse proxy is a supported setup (`AppState::with_base_url`, `is_base_origin`), and there the peer is always the proxy, so every visitor counts against the same five-failure window.

**Why it matters**: Any anonymous visitor can keep the admin locked out indefinitely with five wrong logins every 15 minutes, and per-client limiting is effectively off. There is no setting to name a trusted proxy and read the forwarded address from it.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 An explicit, off-by-default setting names the trusted proxy (or proxies) whose `Forwarded`/`X-Forwarded-For` value is used as the client address; without it the peer address is used as today
- [x] #2 The limitation is stated where `VALYCHECK_BASE_URL`/proxy deployment is documented
- [x] #3 Tests cover both modes, including a forged header from an untrusted peer being ignored

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.06; parent link cleared at triage so the finding can join a wave.

New opt-in setting VALYCHECK_TRUSTED_PROXIES / --trusted-proxy (comma-separated IPs), AppState::with_trusted_proxies. When the peer is trusted, the rightmost X-Forwarded-For hop that is not a trusted proxy is the client; otherwise the peer address is used. Only X-Forwarded-For is read (the RFC 7239 Forwarded header is not), which is what nginx, Caddy and Traefik set by default. Documented in the README configuration table, packaging/deb/valycheck.env and a PLAN.md decision. Tests: the_client_is_the_peer_unless_the_peer_is_a_trusted_proxy (both modes, forged header from an untrusted peer, prepended values) and behind_a_trusted_proxy_each_forwarded_client_has_its_own_limit.

<!-- SECTION:NOTES:END -->
