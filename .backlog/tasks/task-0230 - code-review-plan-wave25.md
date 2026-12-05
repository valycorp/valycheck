---
id: TASK-0230
title: 'code-review-plan-wave25'
status: Done
assignee: []
created_date: '2026-12-05 10:16'
updated_date: '2026-12-05 10:31'
labels:
  - code-review-wave
dependencies:
  - TASK-0199
  - TASK-0200
  - TASK-0201
  - TASK-0202
  - TASK-0203
  - TASK-0204
modified_files:
  - crates/checks/src/dns.rs
  - crates/checks/src/snmp.rs
  - crates/checks/src/ping.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
code-review-plan-wave25
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->

<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
checks hygiene: capped down reasons in dns/snmp, encode_oid readability, assert_matches!, hermetic ping test
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Overlaps: none

Branch: code-review/TASK-0230
Worktree: /Users/rsvaleri/projects/.wave-TASK-0230

<!-- SECTION:NOTES:END -->
