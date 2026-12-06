---
id: TASK-0324
title: 'The SQLite admin check accepts a password hash with an uppercase argon2id prefix, which the store refuses'
status: Done
assignee: []
created_date: '2026-12-06 15:18'
updated_date: '2026-12-06 16:02'
labels:
  - code-review-rust
  - test-quality
dependencies: []
parent_task_id: 'TASK-0325'
modified_files:
  - crates/store/migrations/0003_auth.sql
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/store/migrations/0003_auth.sql:8`

**What**: the `admin.password_hash` check is `password_hash LIKE '$argon2id$%'`. SQLite's `LIKE` ignores ASCII case unless `PRAGMA case_sensitive_like` is on, and the store does not set it, so on SQLite the schema accepts `$ARGON2ID$...`, which the store's Rust check (`starts_with("$argon2id$")` in `crates/store/src/admin.rs`) refuses. Postgres `LIKE` is case-sensitive, so there the two agree. The store never writes such a row, but the check is the backstop for rows written past it (a hand edit, a restore), and on SQLite it is looser than the rule it backs.

**Why it matters**: the schema and the store disagree on where the boundary is on one backend; a migration edit cannot fix it (applied migrations are checksummed), so it needs a new migration that rebuilds `admin` with a case-sensitive test such as `substr(password_hash, 1, 10) = '$argon2id$'` or `GLOB '$argon2id$*'`.

**Origin**: discovered during TASK-0322 while fixing TASK-0314 (the boundary-agreement tests).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 On both backends the schema refuses an admin row whose password hash starts with an uppercase `$ARGON2ID$`, and a store test shows it, alongside the store's own refusal

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Fixed by new migration 0012_admin_hash_case (0003 is checksummed). SQLite: rebuilds `admin` with `password_hash GLOB '$argon2id$*'` (case-sensitive); the copy lowercases the prefix so a row the old LIKE check took never fails the migration; the `admin_totp` row is kept in a temp table across the drop because `admin_totp.id REFERENCES admin ON DELETE CASCADE` and foreign keys are on. Postgres: explicit no-op `SELECT 1` (LIKE is case-sensitive there; `both_backends_have_the_same_migrations` requires the twin file). Tests in crates/store/src/lib.rs: uppercase `$ARGON2ID$` row added to the admin check cases; new store-suite case `the_store_and_the_schema_agree_an_uppercase_argon2id_prefix_is_not_argon2id` (store refusal + schema refusal, both backends); SQLite test `rebuilding_the_admin_table_keeps_the_admin_and_its_totp_key` (run_to(11), then full migrate). ops verify, ops test, ops test-ignored (Docker Postgres) pass.
<!-- SECTION:NOTES:END -->
