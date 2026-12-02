---
id: TASK-0121
title: 'SEC-29: Store::connect accepts a Postgres URL without sslmode, which sqlx treats as prefer (unverified TLS with plaintext fallback)'
status: Done
assignee: []
created_date: '2026-12-01 19:50'
updated_date: '2026-12-01 22:33'
labels:
  - code-review-rust
  - security
dependencies: []
parent_task_id: 'TASK-0159'
modified_files:
  - crates/store/src/lib.rs
  - crates/store/src/database.rs
priority: medium
ordinal: 1000
dedup_key: 'SEC-29:crates/store/src/lib.rs:Store::connect'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/store/src/lib.rs:128-129`, `crates/store/src/database.rs:49-56`

**What**: `PostgresUrl::from_str` checks only the scheme and that sqlx parses the URL, and `Store::connect` passes `url.options()` straight to the pool. sqlx-postgres 0.9 defaults `sslmode` to `Prefer` (`sqlx-postgres/src/options/mod.rs:211`): it tries TLS without verifying the certificate and falls back to plaintext when the server, or anyone on the path, declines. The README example uses `sslmode=verify-full`, but a URL written without it (the form the doc comment's own first test case uses, `postgres://u:p@db:5432/valycheck`) connects silently in that mode.

**Why it matters**: The store carries the admin's argon2 hash, the raw TOTP key, session records and API token hashes. A remote Postgres reached over an untrusted network can be downgraded to plaintext or intercepted with any certificate, with nothing in the logs. Secure defaults (SEC-29) mean TLS is on unless the operator opts out.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 A Postgres URL with no explicit `sslmode` either gets a verifying default (`verify-full`) or is refused/warned about for a non-loopback, non-socket host; an explicit `sslmode` is always honoured
- [x] #2 The effective TLS mode is logged once at connect, without the password
- [x] #3 A unit test covers the URL with no `sslmode`, an explicit `sslmode=disable`, and a loopback or socket host

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.05; parent link cleared at triage so the finding can join a wave.

No sslmode in the URL and no PGSSLMODE: a non-loopback, non-socket host gets verify-full; localhost/loopback/socket keep sqlx prefer; explicit sslmode/ssl-mode always honoured. Store::connect logs the effective mode with the redacted URL (tracing info). README documents the default. Unit tests cover no sslmode, explicit disable/require, PGSSLMODE, and loopback/socket hosts.

<!-- SECTION:NOTES:END -->
