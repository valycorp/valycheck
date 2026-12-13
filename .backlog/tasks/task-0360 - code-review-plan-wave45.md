---
id: TASK-0360
title: 'code-review-plan-wave45'
status: Done
assignee: []
created_date: '2026-12-12 17:47'
updated_date: '2026-12-12 23:34'
labels:
  - code-review-wave
dependencies:
  - TASK-0328
  - TASK-0329
  - TASK-0330
  - TASK-0331
  - TASK-0332
  - TASK-0333
modified_files:
  - crates/core/src/check/http.rs
  - crates/core/src/check/websocket.rs
  - crates/core/src/check.rs
  - crates/core/src/check/smtp.rs
  - crates/core/src/check/snmp.rs
  - crates/core/src/interval.rs
  - crates/core/src/check/docker.rs
  - crates/core/src/assertion.rs
  - crates/core/src/assert.rs
  - crates/core/src/check/redact.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
code-review-plan-wave45
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->

<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
Core check config validation at load: headers, hosts, Interval, DockerHost, empty body assertions, redact_url property tests
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Overlaps: none

Branch: code-review/TASK-0360
Worktree: /Users/rsvaleri/projects/.wave-TASK-0360

<!-- SECTION:NOTES:END -->
