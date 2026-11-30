---
id: TASK-0047
title: 'checks: SNMP'
status: Done
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-30 18:28'
labels:
  - phase-4
  - checks
dependencies:
  - TASK-0018
  - TASK-0020
parent_task_id: 'TASK-0005'
modified_files: []
priority: low
ordinal: 1000
dedup_key: 'plan-p4-snmp'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
SNMP v2c GET of an OID with value assertion. Evaluate crate maturity first; skip if no boring crate exists. Adding a kind touches: core `Check` variant + serde, `checks::run`, form fields in the monitor editor (if p2-crud landed), metrics `kind` label.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Fixture or snmpd container test

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
SNMP v2c GET with a hand-written BER encoder/decoder in crates/checks/src/snmp.rs (no SNMP crate; see the 2026-11-30 decision in plans/PLAN.md). Tested against a UDP responder: unit tests in snmp.rs and the e2e kinds::snmp_monitors fixture (up, down, flapping, slow, retries).
<!-- SECTION:NOTES:END -->
