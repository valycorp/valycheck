---
id: TASK-0033
title: 'web: add/edit/pause/delete monitors'
status: To Do
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-29 12:19'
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

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
From TASK-0023 (PR #15): a File monitor removed from valycheck.toml is kept in the store, Paused, with its beats and rollups. The UI should let the admin delete File monitors that are no longer in the config (store.delete_monitor). Note: Paused on a File monitor currently means 'not in the config' (startup revives Paused file monitors that are in the file); if this task adds pause for File monitors it needs a way to tell an admin pause from an orphan.

From TASK-0025: a UI push monitor needs only a token (128-bit+ random) in its PushCheck; Command::Add/Restart opens its push inbox automatically. Tokens should be unique: Pushes delivers to every monitor whose token matches.
From TASK-0026 (feat/metrics): validate UI-entered labels with valycheck_core::check_labels (reserved names alertname/kind/monitor/state, no __ prefix, no two labels with the same Prometheus name), as valycheck.toml does.

<!-- SECTION:NOTES:END -->
