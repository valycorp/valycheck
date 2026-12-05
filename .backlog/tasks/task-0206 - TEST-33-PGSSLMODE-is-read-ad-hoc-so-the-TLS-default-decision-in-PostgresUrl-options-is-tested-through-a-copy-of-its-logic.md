---
id: TASK-0206
title: 'TEST-33: PGSSLMODE is read ad hoc, so the TLS-default decision in PostgresUrl::options is tested through a copy of its logic'
status: To Do
assignee: []
created_date: '2026-12-04 23:48'
updated_date: '2026-12-05 10:16'
labels:
  - code-review-rust
  - test
dependencies: []
parent_task_id: 'TASK-0228'
modified_files:
  - crates/store/src/database.rs
priority: low
ordinal: 1000
dedup_key: 'TEST-33:crates/store/src/database.rs:PostgresUrl::options'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/store/src/database.rs:47 (env read), crates/store/src/database.rs:179 (test helper re-implementing it)`

**What**: `PostgresUrl::options` computes `explicit = self.names_sslmode() || std::env::var_os("PGSSLMODE").is_some()` inline, reading the process environment with no injection point. The tests cannot set the variable safely, so the test helper `ssl_mode(url, explicit_env)` re-implements the same expression (`url.names_sslmode() || explicit_env`) and calls `with_tls_default` directly. The production line that combines the URL and the environment is therefore never executed with `PGSSLMODE` set; the only test that calls `options()` (`connections_carry_the_statement_and_lock_timeouts`) uses a loopback host, where the result does not depend on it.

**Why it matters**: This expression decides whether a remote Postgres connection gets `sslmode=verify-full` or falls back to sqlx's `prefer` (unverified TLS, plaintext fallback). A regression in it, such as dropping or inverting the `PGSSLMODE` check, passes every test, because the tests assert against their own copy of the logic rather than the shipped one.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 The environment lookup is separated from the decision: `options()` reads `PGSSLMODE` once and delegates to a private function taking that fact as a parameter, which builds the full `PgConnectOptions`
- [ ] #2 The tests call that function instead of recomputing `explicit`, covering a remote host with and without the environment override, and the `ssl_mode` test helper no longer duplicates production logic
<!-- AC:END -->
