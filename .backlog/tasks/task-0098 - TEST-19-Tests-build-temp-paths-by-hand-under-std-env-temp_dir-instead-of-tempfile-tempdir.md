---
id: TASK-0098
title: 'TEST-19: Tests build temp paths by hand under std::env::temp_dir() instead of tempfile::tempdir()'
status: Done
assignee: []
created_date: '2026-12-01 19:49'
updated_date: '2026-12-01 22:37'
labels:
  - code-review-rust
  - test-quality
dependencies: []
parent_task_id: 'TASK-0153'
modified_files:
  - tests/cli.rs
  - src/config/tests.rs
  - src/backup.rs
priority: low
ordinal: 1000
dedup_key: 'TEST-19:tests/cli.rs:temp_file'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `tests/cli.rs:36`, `src/config/tests.rs:261`, `src/config/tests.rs:316`, `src/backup.rs:336`

**What**: `tests/cli.rs::temp_file` creates `$TMPDIR/valycheck-cli-<pid>-<name>/` and never removes it. `load_names_the_file_in_its_errors` and `reload_swaps_a_valid_file_and_keeps_the_old_one_on_error` create `valycheck-config-<pid>` / `valycheck-reload-<pid>` and remove them only on the last line, so a failed assertion leaves them behind. `a_postgres_store_is_not_backed_up` asserts that the fixed path `$TMPDIR/valycheck-never-written.db` does not exist, which any other process or earlier run can falsify. `tempfile` is already a dev-dependency and used by the other tests.

**Why it matters**: Leaked directories accumulate on developer machines and CI runners; the fixed shared path is a flakiness source.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 All four sites use tempfile::tempdir() (kept alive for the test) and no test references std::env::temp_dir()
- [x] #2 No manual remove_dir_all cleanup remains

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.01; parent link cleared at triage so the finding can join a wave.

All four sites use tempfile::tempdir(); no manual remove_dir_all remains. The remaining std::env::temp_dir() in crates/store/src/lib.rs (Postgres suite test) is tracked by TASK-0139.

<!-- SECTION:NOTES:END -->
