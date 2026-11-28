---
id: TASK-0033
title: 'web: add/edit/pause/delete monitors'
status: To Do
assignee: []
created_date: '2026-11-28 20:48'
labels:
  - phase-2
  - web
  - ui
dependencies:
  - TASK-0029
  - TASK-0028
  - TASK-0023
parent_task_id: 'TASK-0003'
modified_files:
  - crates/web/src/views/monitor_form.rs
priority: high
ordinal: 1000
dedup_key: 'plan-p2-crud'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
htmx forms per check kind (Http/Tcp/Dns/Ping/Push, assertions editor). Parse form → core types (same validation as TOML). Ui monitors are editable; File monitors render read-only with a "managed by valycheck.toml" note. Save → store → `Command::Restart`. Pause/resume, delete with confirm. Push monitors show their URL (VALYCHECK_BASE_URL).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Handler tests for create/edit/pause/delete and validation errors
- [ ] #2 Editing a File monitor is refused server-side, not just hidden
<!-- AC:END -->
