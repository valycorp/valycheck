---
id: TASK-0324
title: 'The SQLite admin check accepts a password hash with an uppercase argon2id prefix, which the store refuses'
status: To Do
assignee: []
created_date: '2026-12-06 15:18'
updated_date: '2026-12-06 15:57'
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
- [ ] #1 On both backends the schema refuses an admin row whose password hash starts with an uppercase `$ARGON2ID$`, and a store test shows it, alongside the store's own refusal
<!-- AC:END -->
