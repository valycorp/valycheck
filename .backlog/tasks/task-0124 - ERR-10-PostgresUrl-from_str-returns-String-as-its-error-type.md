---
id: TASK-0124
title: 'ERR-10: PostgresUrl::from_str returns String as its error type'
status: Done
assignee: []
created_date: '2026-12-01 19:50'
updated_date: '2026-12-01 22:33'
labels:
  - code-review-rust
  - idioms
dependencies: []
parent_task_id: 'TASK-0159'
modified_files:
  - crates/store/src/database.rs
priority: medium
ordinal: 1000
dedup_key: 'ERR-10:crates/store/src/database.rs:PostgresUrl::from_str'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/store/src/database.rs:44-57`

**What**: `impl FromStr for PostgresUrl` declares `type Err = String` and builds its two failures with `to_owned()` and `format!("invalid Postgres URL: {e}")`. This is public API of the crate (`pub use database::PostgresUrl`), consumed by the binary's clap parser in `src/config.rs`.

**Why it matters**: A `String` error does not implement `std::error::Error`, cannot be matched on (wrong scheme vs. rejected by sqlx), drops the sqlx parse error as a `source`, and the tests have to assert on message substrings (`err.contains("postgres://")`). The crate already has a domain error enum to follow.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 `PostgresUrl::from_str` returns a typed error implementing `std::error::Error` (its own small enum or a variant of `Error`) that distinguishes a wrong scheme from an unparsable URL
- [x] #2 The error still never repeats the URL or its password, and the existing test for that is kept
- [x] #3 `src/config.rs` compiles against the new error type

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.05; parent link cleared at triage so the finding can join a wave.

PostgresUrl::from_str returns PostgresUrlError { Scheme, Invalid(sqlx::Error) } with the sqlx error as source(); Display never repeats the URL; password test kept and extended. src/config.rs builds the clap message from the error and its causes.

<!-- SECTION:NOTES:END -->
