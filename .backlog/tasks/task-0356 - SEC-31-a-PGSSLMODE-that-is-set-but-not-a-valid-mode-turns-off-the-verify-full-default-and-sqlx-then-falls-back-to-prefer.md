---
id: TASK-0356
title: 'SEC-31: a PGSSLMODE that is set but not a valid mode turns off the verify-full default, and sqlx then falls back to prefer'
status: Done
assignee: []
created_date: '2026-12-12 17:32'
updated_date: '2026-12-12 23:38'
labels:
  - code-review-rust
  - security
dependencies: []
parent_task_id: 'TASK-0363'
modified_files:
  - crates/store/src/database.rs
priority: medium
ordinal: 1000
dedup_key: 'SEC-31:crates/store/src/database.rs:PostgresUrl::options'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/store/src/database.rs:48-57` (`PostgresUrl::options`, `options_given`)

**What**: `options` decides "the operator named a TLS mode" with `std::env::var_os("PGSSLMODE").is_some()`. That is true for any value, including an empty one (`PGSSLMODE=`), a typo (`verify_full`, `verifyfull`, `required`) or non-UTF-8 bytes. sqlx reads the same variable with `var("PGSSLMODE").ok().and_then(|v| v.parse().ok()).unwrap_or_default()` (sqlx-postgres 0.9.1, `options/mod.rs:103`), so a value it cannot parse silently becomes `PgSslMode::Prefer`. The two together: `explicit` is true, `with_tls_default` leaves the options alone, and a remote server is connected to with `prefer` (unverified TLS that falls back to plaintext) instead of the `verify-full` the type's docs and the README promise. A bad `sslmode` in the URL is refused by sqlx (`value.parse().map_err(Error::config)?`); the environment variable has no such check. The test `a_remote_server_is_verified_unless_the_url_says_otherwise` only passes a bool, so the value is never looked at.

**Why it matters**: an operator who meant to tighten TLS and mistyped the mode gets the weakest non-disabled mode, with no error and a log line (`tls = Prefer`) that is easy to miss. The store carries the admin hash, the raw TOTP key and every check's credentials over that connection. A security default that an invalid setting switches off fails open (SEC-31); TASK-0121 added the default, this is the hole left in it.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 A PGSSLMODE that is set but is not a mode sqlx parses (empty, a typo, not UTF-8) does not count as an explicit mode: either Store::connect fails naming PGSSLMODE (without the URL), or the verify-full default still applies to a remote server
- [x] #2 A valid PGSSLMODE is still honoured for a remote server, as now
- [x] #3 A test covers an empty and a mistyped PGSSLMODE value through the shipped decision code, without setting the process environment

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0327.05; parent link cleared at triage so the wave can own it.

PGSSLMODE counts as explicit only when it parses as a PgSslMode (is_sslmode); an empty, mistyped or non-UTF-8 value is ignored with a warning and the verify-full default applies. options_given takes an Env {sslmode, hostaddr}; test a_pgsslmode_that_is_not_a_mode_leaves_the_default_on.

<!-- SECTION:NOTES:END -->
