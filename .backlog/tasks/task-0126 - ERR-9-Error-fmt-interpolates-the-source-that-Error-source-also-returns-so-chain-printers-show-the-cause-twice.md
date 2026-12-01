---
id: TASK-0126
title: 'ERR-9: Error::fmt interpolates the source that Error::source also returns, so chain printers show the cause twice'
status: To Do
assignee: []
created_date: '2026-12-01 19:50'
updated_date: '2026-12-01 22:06'
labels:
  - code-review-rust
  - idioms
dependencies: []
parent_task_id: 'TASK-0159'
modified_files:
  - crates/store/src/error.rs
priority: low
ordinal: 1000
dedup_key: 'ERR-9:crates/store/src/error.rs:Error::fmt'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/store/src/error.rs:56` (`Db`), `:57` (`Migrate`), `:64-66` (`Backup`), with `source()` at `:75-77`

**What**: The `Display` arms write `"database error: {e}"`, `"migration failed: {e}"` and `"cannot back up to {path}: {source}"`, and `source()` returns the same inner error for all three. This is the hand-written form of `#[error("...: {0}")]` on a `#[from]` field.

**Why it matters**: Anything that walks the chain (`anyhow`'s `{:#}`, a `Box<dyn Error>` reporter, a tracing error layer) prints the cause twice. Today the callers log with plain `{e}` (`src/jobs.rs:46,53`, `src/scheduler.rs:515`), which is the only reason the message looks right; the fix therefore has to change both sides.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Each of the three variants either says only what this layer was doing and leaves the cause to `source()`, or stops returning it from `source()`; not both
- [ ] #2 Call sites that log store errors with `{e}` are updated so the cause is still visible in the log line
- [ ] #3 A test pins the rendered message and the chain for `Error::Backup`
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.05; parent link cleared at triage so the finding can join a wave.
<!-- SECTION:NOTES:END -->
