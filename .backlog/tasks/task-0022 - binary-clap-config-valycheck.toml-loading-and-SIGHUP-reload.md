---
id: TASK-0022
title: 'binary: clap config + valycheck.toml loading and SIGHUP reload'
status: To Do
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-28 20:48'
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
- [ ] #1 Env and flag precedence tested
- [ ] #2 Invalid file fails startup with a pointed error; invalid reload keeps old config
- [ ] #3 Diff function is unit-tested
<!-- AC:END -->
