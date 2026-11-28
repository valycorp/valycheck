---
id: TASK-0047
title: 'checks: SNMP'
status: To Do
assignee: []
created_date: '2026-11-28 20:48'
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
- [ ] #1 Fixture or snmpd container test
<!-- AC:END -->
