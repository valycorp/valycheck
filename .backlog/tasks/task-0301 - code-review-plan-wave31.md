---
id: TASK-0301
title: 'code-review-plan-wave31'
status: Done
assignee: []
created_date: '2026-12-05 20:30'
updated_date: '2026-12-05 20:46'
labels:
  - code-review-wave
dependencies:
  - TASK-0266
  - TASK-0268
  - TASK-0270
  - TASK-0271
  - TASK-0272
  - TASK-0273
modified_files:
  - crates/checks/src/dns.rs
  - crates/checks/src/endpoint.rs
  - crates/checks/src/http.rs
  - crates/checks/src/lib.rs
  - crates/checks/src/mqtt.rs
  - crates/checks/src/snmp.rs
  - crates/checks/src/tls.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Checks: production code, DNS, endpoint stream, limits and module layout
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->

<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
The DNS check reads the system resolver configuration synchronously on every run (TASK-0266). Endpoint::connect returns Box<dyn Stream> where a two-variant enum fits (TASK-0268). mqtt::client_id holds the client-id length limit in unexplained literals (TASK-0270). The SNMP OID encoding leaves the BER offsets unexplained (TASK-0271). The snmp module doc narrates why BER is hand-rolled (TASK-0272). lib.rs holds five private helpers, among them certificate code only two modules use (TASK-0273; re-opens a placement TASK-0068 chose on purpose, so it may close as a deliberate exception).
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Overlaps: TASK-0302 (crates/checks/src/dns.rs, crates/checks/src/http.rs, crates/checks/src/lib.rs, crates/checks/src/mqtt.rs, crates/checks/src/tls.rs)

Branch: code-review/TASK-0301
Worktree: /Users/rsvaleri/projects/.wave-TASK-0301

Landed on code-review/run-20261205 by the fan-out runner: all six members Done, pre-merge and integration ops verify clean, fast-forward from d2fd198 to 3cd2dde.

<!-- SECTION:NOTES:END -->
