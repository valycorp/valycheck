---
id: TASK-0314
title: 'Store tests no longer make the schema''s CHECK constraints refuse a value'
status: Done
assignee: []
created_date: '2026-12-06 08:57'
updated_date: '2026-12-06 15:18'
labels:
  - code-review-rust
  - test-quality
dependencies: []
parent_task_id: 'TASK-0322'
modified_files:
  - crates/store/src/test_support.rs
  - crates/store/migrations/0003_auth.sql
  - crates/store/migrations/0007_maintenance.sql
  - crates/store/migrations/0008_totp.sql
  - crates/store/migrations/0009_api_tokens.sql
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/store/src/test_support.rs`, `crates/store/migrations/0003_auth.sql`, `crates/store/migrations/0004_alerts.sql`, `crates/store/migrations/0007_maintenance.sql`, `crates/store/migrations/0008_totp.sql`, `crates/store/migrations/0009_api_tokens.sql` (and their Postgres counterparts)

**What**: the store's refusal tests used to go through the public API and be answered by the tables' `CHECK` constraints, which `assert_violates` matched by sqlx error kind. Since TASK-0280 the store checks those rules in Rust before the query (a blank name, the shape of a token hash, a window that ends before it starts, the length of a TOTP key and of a recovery hash, an argon2id prefix) and returns `Error::Invalid`, so no test reaches the `CHECK`s any more: a migration that lost or loosened one would pass the suite. The helper `assert_violates` was removed with its last user. Unique and foreign-key constraints are still exercised, through `Error::HashTaken`, `Error::EpisodeOpen`, `Error::NoMonitor` and the monitor name and id cases.

**Why it matters**: the checks are the backstop for rows written without going through the store (a hand edit, a restore, an older version), and the Rust checks are only known to agree with them where both are tested.

**Origin**: discovered during TASK-0306 while fixing TASK-0280.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 A store test, run on both backends, writes a row that breaks each table's `CHECK` with plain SQL, past the store's own checks, and asserts the database refuses it
- [x] #2 A test shows the Rust check and the schema's check agree on where the boundary is, such as a name of spaces alone for a maintenance window (allowed) and for a token (refused)

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Store suite cases in crates/store/src/lib.rs (run on SQLite under ops test and on Postgres by the_store_suite_passes_on_postgres under ops test-ignored, both run and passing): the_schema_refuses_rows_that_break_its_checks inserts with plain SQL, per table (admin, admin_totp, totp_recovery_codes, alerts, notifications, maintenance_windows, api_tokens), one row per CHECK that differs from an accepted row in one value and asserts a CheckViolation, then writes the accepted row. Two boundary cases show the Rust check and the schema agree: a window name of spaces is allowed by both and an empty one refused by both; a token name of spaces is refused by both, ' x ' allowed by both, and an uppercase-hex hash refused by both. Helpers execute, assert_check_refuses and blob are in test_support.rs. Checked by hand that dropping the last_step check from 0008_totp.sql fails the test. One disagreement found and filed as TASK-0324: SQLite LIKE makes the admin password-hash check case-insensitive.
<!-- SECTION:NOTES:END -->
