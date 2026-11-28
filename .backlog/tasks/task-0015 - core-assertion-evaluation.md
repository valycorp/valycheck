---
id: TASK-0015
title: 'core: assertion evaluation'
status: To Do
assignee: []
created_date: '2026-11-28 20:48'
labels:
  - phase-1
  - core
dependencies:
  - TASK-0013
parent_task_id: 'TASK-0002'
modified_files:
  - crates/core/src/assert.rs
priority: high
ordinal: 1000
dedup_key: 'plan-p1-assert'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Pure evaluation of `Assertion` against a response summary type (status, body bytes/str, elapsed, cert not_after): Status range, BodyContains (+negate), JsonPointer with `Cmp` ops against serde_json::Value, ResponseTime max, CertExpiresAfter days. Returns the first failed assertion with a human-readable reason for the beat message.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Each Assertion variant has pass/fail unit tests
- [ ] #2 Failure reason strings are stable and tested
<!-- AC:END -->
