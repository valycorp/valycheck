---
id: TASK-0154
title: 'code-review-plan-wave2'
status: Done
assignee: []
created_date: '2026-12-01 22:06'
updated_date: '2026-12-01 22:31'
labels:
  - code-review-wave
dependencies:
  - TASK-0063
  - TASK-0064
  - TASK-0065
  - TASK-0067
  - TASK-0068
  - TASK-0069
modified_files:
  - crates/checks/src/http.rs
  - crates/checks/src/lib.rs
  - crates/checks/src/mqtt.rs
  - crates/checks/src/ping.rs
  - crates/checks/src/redis.rs
  - crates/checks/src/smtp.rs
  - crates/checks/src/sql.rs
  - crates/checks/src/tls.rs
  - crates/checks/src/websocket.rs
priority: medium
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
code-review-plan-wave2
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->

<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
Grouping: valycheck-checks: dedupe TLS/target/timeout plumbing, typed session errors, server-side and overall deadlines
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Overlaps: TASK-0155 (crates/checks/src/http.rs, crates/checks/src/mqtt.rs, crates/checks/src/ping.rs, crates/checks/src/redis.rs, crates/checks/src/smtp.rs)

Branch: code-review/TASK-0154
Worktree: /Users/rsvaleri/projects/.wave-TASK-0154

<!-- SECTION:NOTES:END -->
