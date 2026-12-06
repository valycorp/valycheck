---
id: TASK-0246
title: 'ERR-9: ConfigError::Read prints its source in the message and also returns it from source()'
status: Done
assignee: []
created_date: '2026-12-05 20:08'
updated_date: '2026-12-06 08:28'
labels:
  - code-review-rust
  - error-handling
dependencies: []
parent_task_id: 'TASK-0297'
modified_files:
  - src/config.rs
  - src/main.rs
priority: low
ordinal: 1000
dedup_key: 'ERR-9:src/config.rs:ConfigError'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `src/config.rs:470` and `src/config.rs:479` (`ConfigError`)

**What**: `Display` for `ConfigError::Read` writes `cannot read {path}: {source}`, and `Error::source()` returns that same `io::Error`. A chain-walking printer renders the cause twice (`cannot read /etc/valycheck.toml: No such file or directory (os error 2): No such file or directory (os error 2)`). The impl is hand-written, so no `#[from]` gives it away, but it is the shape ERR-9 flags. TASK-0126 fixed the same shape in the store crate.

**Why it matters**: Nothing in the binary walks the chain today (`fail` prints `Display` only), so the cost is latent: the first error report or handler that does will repeat every cause.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Either `ConfigError::Read`'s message says only what this layer was doing (`cannot read {path}`) with the cause supplied by `source()`, and `fail` prints the chain so the user still sees the I/O error; or `source()` returns `None` for a variant whose message already carries the cause
- [x] #2 `load_names_the_file_in_its_errors` and the `tests/cli.rs` startup-error tests still assert the message a user sees

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
src/config.rs: `ConfigError::source()` returns `None` for both variants, because each message already carries its cause; `Display` and the user-visible message are unchanged, so `load_names_the_file_in_its_errors` and the tests/cli.rs startup-error tests pass untouched.
<!-- SECTION:NOTES:END -->
