---
id: TASK-0135
title: 'TEST-11: store tests assert only is_err() for refused writes, so any failure satisfies them'
status: To Do
assignee: []
created_date: '2026-12-01 19:50'
updated_date: '2026-12-01 22:06'
labels:
  - code-review-rust
  - test-quality
dependencies: []
parent_task_id: 'TASK-0160'
modified_files:
  - crates/store/src/admin.rs
  - crates/store/src/beats.rs
  - crates/store/src/alerts.rs
  - crates/store/src/totp.rs
  - crates/store/src/maintenance.rs
  - crates/store/src/tokens.rs
  - crates/store/src/codec.rs
priority: low
ordinal: 1000
dedup_key: 'TEST-11:crates/store/src/totp.rs:tests'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
<!-- scan confidence: candidates to inspect -->

**File** (all inside `#[cfg(test)]` modules):
- `crates/store/src/admin.rs:137`, `:139`, `:180`
- `crates/store/src/beats.rs:200`
- `crates/store/src/alerts.rs:338`
- `crates/store/src/totp.rs:227`, `:229`, `:230`, `:303`
- `crates/store/src/maintenance.rs:120`, `:121`
- `crates/store/src/tokens.rs:317`, `:319`, `:321`, `:323`
- `crates/store/src/codec.rs:140`, `:141`

**What**: These assert `…await.is_err()` for writes the schema's CHECK, UNIQUE or foreign-key constraints should refuse. They do not look at which error came back. `beats.rs:198` and `monitors.rs:272` in the same suite show the stricter form (`Err(Error::Db(_))`, `is_unique_violation`).

**Why it matters**: A typo in the SQL, a missing table or a connection failure also yields `Err`, so these tests would keep passing if the constraint they name were dropped and something else broke instead. Several guard security checks (argon2-only hashes, TOTP key length, token hash format).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Each listed assertion checks the error shape: the `Error` variant and, for constraint failures, the kind of database error (check, unique or foreign-key violation), or `Error::Encode` / `Error::Corrupt` for the codec cases
- [ ] #2 A helper keeps the assertion to one line per case on both backends
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.05; parent link cleared at triage so the finding can join a wave.
<!-- SECTION:NOTES:END -->
