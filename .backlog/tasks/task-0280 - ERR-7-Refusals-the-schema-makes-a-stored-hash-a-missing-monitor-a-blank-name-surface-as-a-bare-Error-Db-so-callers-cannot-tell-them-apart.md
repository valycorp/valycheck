---
id: TASK-0280
title: 'ERR-7: Refusals the schema makes (a stored hash, a missing monitor, a blank name) surface as a bare Error::Db, so callers cannot tell them apart'
status: Done
assignee: []
created_date: '2026-12-05 20:16'
updated_date: '2026-12-06 08:52'
labels:
  - code-review-rust
  - errors
dependencies: []
parent_task_id: 'TASK-0306'
modified_files:
  - crates/store/src/error.rs
  - crates/store/src/tokens.rs
  - crates/store/src/beats.rs
  - crates/store/src/alerts.rs
  - crates/store/src/maintenance.rs
  - crates/store/src/admin.rs
  - crates/store/src/totp.rs
  - crates/store/src/monitors.rs
priority: medium
ordinal: 1000
dedup_key: 'ERR-7:crates/store/src/error.rs:Error'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/store/src/error.rs:10` (`Error`); the methods that rely on it are `crates/store/src/tokens.rs:168` (`insert_token`), `crates/store/src/beats.rs:66` (`append_beat`) and `:122` (`set_state`), `crates/store/src/alerts.rs:137` (`save_alert`), `crates/store/src/maintenance.rs:48` (`insert_window`), `crates/store/src/admin.rs:49` (`create_admin`) and `:71` (`replace_admin`), `crates/store/src/totp.rs:97` (`enable_totp`) and `:171` (`replace_recovery_codes`)

**What**: the store validates some inputs in Rust and reports them as variants (`Error::NameTaken`, `Error::NotFromFile`, `Error::NoScopes`), and leaves the rest to `CHECK`, `UNIQUE` and `FOREIGN KEY` constraints, which come back as `Error::Db(sqlx::Error)`. Each method's `# Errors` section names the conditions, but the caller gets the same variant for all of them and can only tell them apart by unpacking sqlx's error: `e.as_database_error()` and then `kind()`, `constraint()` or `message()`.

- `insert_token`: a blank name, a hash that is not 64 lowercase hex digits, and a hash already stored are all `Error::Db` (the last one a `UniqueViolation`).
- `append_beat` and `set_state`: a monitor that no longer exists is a `ForeignKeyViolation` inside `Error::Db`.
- `save_alert`: a second open episode of a fingerprint breaks the partial unique index `alerts_open`; `Error::Db`.
- `insert_window`: a blank name or an end at or before the start; `Error::Db`.
- `create_admin` and `replace_admin`: a blank username or a hash that is not argon2id; `Error::Db`.
- `enable_totp` and `replace_recovery_codes`: a key under 16 bytes or a recovery hash that is not 64 characters; `Error::Db`.

The store itself already needs this unpacking: `is_name_violation` (`crates/store/src/monitors.rs:124`) matches a constraint name on Postgres and a message substring (`"monitors.name"`) on SQLite to turn one such error into `Error::NameTaken`.

**Why it matters**: the public `Error` is the contract between the store and the web and alerting crates. A beat for a monitor deleted a moment ago, a token whose hash is already stored and a blank name are expected conditions a caller may want to answer specifically, yet they are indistinguishable from a lost connection or a typo in the SQL, so the callers map everything but `NameTaken` to an internal error (`store_failed` in `crates/web/src/manage.rs` is one example). Matching on sqlx's kinds and messages in callers would leak the driver into other crates and repeat the backend-specific matching the store does once today.

**Options**: check in Rust before the query and return a variant (`NotFound(MonitorId)`, `HashTaken`, `Invalid { what, reason }`), or keep the constraints and translate the known violations once, next to `is_name_violation`, where the backend is known.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 append_beat, set_state and save_alert report a monitor that does not exist as their own Error variant, not as Error::Db
- [x] #2 insert_token reports a hash that is stored already with a variant distinct from a malformed hash or a blank name
- [x] #3 Every condition a method's # Errors section names as a rule about the value (blank name, hash shape, window end before start, key length) is either checked in Rust and returned as a variant, or translated once in the store; no method documents it as Error::Db
- [x] #4 The translation of a constraint violation is written once, where the backend is known, and no caller outside crates/store matches on sqlx error kinds, codes or messages
- [x] #5 the_table_checks_refuse_bad_tokens, beats_and_state_need_a_monitor_and_go_with_it, two_open_episodes_of_one_fingerprint_are_refused and the admin, window and TOTP refusal tests assert the new variants on both backends

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
New `Error` variants: `NoMonitor(MonitorId)` (append_beat, set_state, save_alert), `HashTaken` (insert_token), `EpisodeOpen(u64)` (save_alert), `NoAdmin` (enable_totp), `Invalid { what, reason }`. Value rules (blank name, hash shape, window end, key and code length) are checked in Rust before the query, mirroring the schema's checks, which stay as the backstop; the constraints remain the backstop. Constraint violations are translated once in `crates/store/src/error.rs` (`is_foreign_key_violation`, `is_unique_violation`, `is_violation_of`), which `monitors.rs` now uses too; no caller outside the store matches on sqlx errors (none did before either). `alerts_open` is translated by kind on purpose: SQLite reports it as `UNIQUE constraint failed: alerts.fingerprint`, naming no index. The now unused `Violation`/`assert_violates` test helpers were removed from `test_support.rs`. Tests pass on SQLite (`ops test`) and on Postgres (`ops test-ignored`).
<!-- SECTION:NOTES:END -->
