---
id: TASK-0022
title: 'binary: clap config + valycheck.toml loading and SIGHUP reload'
status: Done
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-28 22:30'
labels:
  - phase-1
  - config
dependencies:
  - TASK-0013
parent_task_id: 'TASK-0002'
modified_files:
  - src/config.rs
priority: high
ordinal: 1000
dedup_key: 'plan-p1-config'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
clap derive with `env`: VALYCHECK_DATA_DIR, VALYCHECK_LISTEN (127.0.0.1:3001), VALYCHECK_LOG, VALYCHECK_BASE_URL, VALYCHECK_CONFIG, VALYCHECK_RETENTION. Parse `valycheck.toml` `[[monitor]]` into core types (deny_unknown_fields), validate once (unique names, sane intervals). Reload on SIGHUP: compute a diff (added/changed/removed File monitors) that the scheduler applies; a bad reload keeps the old config and logs the error. `[[receiver]]`/`[[route]]` parsing is added in phase 3 (TASK-0035); until then reserve those keys so the plan's example file parses.

<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Env and flag precedence tested
- [x] #2 Invalid file fails startup with a pointed error; invalid reload keeps old config
- [x] #3 Diff function is unit-tested

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Implemented in src/config.rs (+ src/config/tests.rs, tests/cli.rs); main.rs parses Settings, loads the file and exits non-zero with "valycheck: invalid <path>: <toml error with line/col>" on a bad file.
Decisions:
- VALYCHECK_DATA_DIR defaults to "data"; VALYCHECK_CONFIG is optional (no file = no file monitors); VALYCHECK_LOG defaults to "info"; VALYCHECK_BASE_URL is a plain optional string for now.
- VALYCHECK_RETENTION is a Retention type in the binary: jiff Span with days as 24h ("30d", "1w", "720h"); months/years rejected. Core's Interval rejects day units, and core is out of scope here.
- Added --check-config: validate, print the effective settings and file monitors, exit. It is how tests/cli.rs checks env/flag precedence in a clean child process (no unsafe set_var).
- Validation beyond core's per-monitor checks: unique names (= ids) and an interval floor of 1s.
- [[receiver]]/[[route]] are accepted as arrays of tables and ignored until TASK-0035.
- diff() and reload() are pure/sync; the SIGHUP signal listener is not wired yet: it belongs with the tokio runtime and signal handling of the scheduler (TASK-0023), which also consumes the Diff and logs reload errors.
- ops deps (cargo machete) fails inside .claude/worktrees because machete loads the parent checkout's root Cargo.toml; it passes in a worktree outside the repo.
<!-- SECTION:NOTES:END -->
