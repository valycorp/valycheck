---
id: TASK-0027
title: 'Wire the binary and add per-kind fixture end-to-end tests'
status: To Do
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-29 11:04'
labels:
  - phase-1
  - integration
dependencies:
  - TASK-0017
  - TASK-0018
  - TASK-0019
  - TASK-0025
  - TASK-0026
  - TASK-0021
parent_task_id: 'TASK-0002'
modified_files:
  - src/main.rs
  - tests/
priority: high
ordinal: 1000
dedup_key: 'plan-p1-e2e'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
main.rs wiring: config → store → scheduler → web, rollup job, SIGHUP reload. Integration tests per check kind with fixture servers: up / down / flapping / slow / retries produce the expected transition sequences end to end (store contents + broadcast events). This closes the phase-1 "done when".
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Per-kind e2e tests pass under nextest
- [ ] #2 `valycheck --config example.toml` runs and serves /metrics/monitors
- [ ] #3 Committed example `valycheck.toml`
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
From TASK-0023 (feat/scheduler): src/main.rs already opens the store in data_dir/valycheck.db, syncs file monitors into it, runs Scheduler with the Checks runner, installs SIGINT/SIGTERM shutdown and SIGHUP reload (Reloader), initialises tracing from VALYCHECK_LOG and logs transitions (scheduler::log_transitions). Still to wire: web server (AppState gets scheduler::Handle for commands and subscribe()), rollup/retention job.
<!-- SECTION:NOTES:END -->
