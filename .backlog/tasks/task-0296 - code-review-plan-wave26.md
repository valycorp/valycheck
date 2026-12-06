---
id: TASK-0296
title: 'code-review-plan-wave26'
status: Done
assignee: []
created_date: '2026-12-05 20:30'
updated_date: '2026-12-06 08:26'
labels:
  - code-review-wave
dependencies:
  - TASK-0236
  - TASK-0239
  - TASK-0240
  - TASK-0241
  - TASK-0248
modified_files:
  - src/app/alerting.rs
  - src/scheduler.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Scheduler and alert forwarder: state on store errors and on reload
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->

<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
The scheduler and the alert forwarder mishandle store read errors and SIGHUP reloads. The forwarder drops a transition when the monitor cannot be read (TASK-0236) and does not say which events it ignores (TASK-0241). The scheduler starts a monitor whose stored health cannot be read from an invented Up, which un-pauses a paused monitor (TASK-0239), stores a removed file monitor Paused before its task has stopped (TASK-0240). Resync and the file-monitor sync read the store once per monitor, serially (TASK-0248).
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Overlaps: none

Branch: code-review/TASK-0296
Worktree: /Users/rsvaleri/projects/.wave-TASK-0296

<!-- SECTION:NOTES:END -->
