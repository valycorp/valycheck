---
id: TASK-0176
title: 'code-review-plan-wave13'
status: To Do
assignee: []
created_date: '2026-12-02 19:53'
updated_date: '2026-12-02 19:54'
labels:
  - code-review-wave
dependencies:
  - TASK-0163
  - TASK-0166
  - TASK-0171
modified_files:
  - crates/checks/src/tcp.rs
  - crates/web/src/manage/form.rs
  - crates/checks/src/ping.rs
  - crates/web/src/metrics/tests.rs
  - crates/core/src/check/http.rs
  - crates/checks/src/http.rs
  - README.md
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
code-review-plan-wave13
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->

<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
Checks follow-ups: make the tcp unanswered-connect test deterministic where the OS refuses connects to a full queue (0163), NonZero<u8> spelling for PingCheck users (0166), per-monitor opt-in for cross-host HTTP redirects plus user docs for the same-host default (0171).
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Overlaps: none
<!-- SECTION:NOTES:END -->
