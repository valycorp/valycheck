---
id: TASK-0018
title: 'checks: TCP and DNS checks; checks::run dispatch'
status: To Do
assignee: []
created_date: '2026-11-28 20:48'
labels:
  - phase-1
  - checks
dependencies:
  - TASK-0013
parent_task_id: 'TASK-0002'
modified_files:
  - crates/checks/src/lib.rs
  - crates/checks/src/tcp.rs
  - crates/checks/src/dns.rs
priority: high
ordinal: 1000
dedup_key: 'plan-p1-tcpdns'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Establish `pub async fn run(&Check) -> Outcome` dispatch in `crates/checks` (Push returns nothing: it is passive). TCP connect with timeout. DNS via hickory-resolver: name, record type, optional resolver, expected values.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 TCP: open/closed/timeout fixture tests
- [ ] #2 DNS: tests against a local hickory test server or fixture (no internet in tests)
<!-- AC:END -->
