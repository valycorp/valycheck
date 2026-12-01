---
id: TASK-0142
title: 'SEC-29: Login rate limit keys on the TCP peer address, so behind a reverse proxy all clients share one window'
status: To Do
assignee: []
created_date: '2026-12-01 19:50'
updated_date: '2026-12-01 22:06'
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
- [ ] #1 An explicit, off-by-default setting names the trusted proxy (or proxies) whose `Forwarded`/`X-Forwarded-For` value is used as the client address; without it the peer address is used as today
- [ ] #2 The limitation is stated where `VALYCHECK_BASE_URL`/proxy deployment is documented
- [ ] #3 Tests cover both modes, including a forged header from an untrusted peer being ignored
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.06; parent link cleared at triage so the finding can join a wave.
<!-- SECTION:NOTES:END -->
