---
id: TASK-0155
title: 'code-review-plan-wave3'
status: To Do
assignee: []
created_date: '2026-12-01 22:06'
updated_date: '2026-12-01 22:06'
labels:
  - code-review-wave
dependencies:
  - TASK-0066
  - TASK-0070
  - TASK-0071
modified_files:
  - crates/checks/Cargo.toml
  - crates/checks/src/dns.rs
  - crates/checks/src/http.rs
  - crates/checks/src/mqtt.rs
  - crates/checks/src/ping.rs
  - crates/checks/src/redis.rs
  - crates/checks/src/smtp.rs
  - crates/checks/src/snmp.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
code-review-plan-wave3
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->

<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
Grouping: valycheck-checks: redirect policy and test quality (capability-gated tests, parser property tests)
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Overlaps: TASK-0154 (crates/checks/src/http.rs, crates/checks/src/mqtt.rs, crates/checks/src/ping.rs, crates/checks/src/redis.rs, crates/checks/src/smtp.rs)
<!-- SECTION:NOTES:END -->
