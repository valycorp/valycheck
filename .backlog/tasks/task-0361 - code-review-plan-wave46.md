---
id: TASK-0361
title: 'code-review-plan-wave46'
status: Done
assignee: []
created_date: '2026-12-12 17:47'
updated_date: '2026-12-12 23:30'
labels:
  - code-review-wave
dependencies:
  - TASK-0338
  - TASK-0339
  - TASK-0340
  - TASK-0341
  - TASK-0342
modified_files:
  - crates/checks/src/dns.rs
  - crates/checks/src/sql.rs
  - crates/checks/src/endpoint.rs
  - crates/checks/src/tcp.rs
  - crates/checks/src/smtp.rs
  - crates/checks/src/snmp.rs
  - crates/checks/src/docker.rs
  - crates/checks/src/websocket.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
code-review-plan-wave46
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->

<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
valycheck-checks probes: DNS resolver cache, sql close, host:port formatting, shared down-reason truncation, docker reason test
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Overlaps: none

Branch: code-review/TASK-0361
Worktree: /Users/rsvaleri/projects/.wave-TASK-0361

<!-- SECTION:NOTES:END -->
