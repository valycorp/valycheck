---
id: TASK-0300
title: 'code-review-plan-wave30'
status: Done
assignee: []
created_date: '2026-12-05 20:30'
updated_date: '2026-12-06 10:01'
labels:
  - code-review-wave
dependencies:
  - TASK-0237
  - TASK-0250
  - TASK-0256
  - TASK-0259
modified_files:
  - crates/core/src/assert.rs
  - crates/core/src/assertion.rs
  - crates/core/src/check.rs
  - crates/core/src/check/database.rs
  - crates/core/src/check/docker.rs
  - crates/core/src/check/http.rs
  - crates/core/src/check/mqtt.rs
  - crates/core/src/check/push.rs
  - crates/core/src/check/redact.rs
  - crates/core/src/check/smtp.rs
  - crates/core/src/check/snmp.rs
  - crates/core/src/check/websocket.rs
  - crates/core/src/event.rs
  - crates/core/src/interval.rs
  - crates/core/src/monitor.rs
  - crates/core/src/rollup.rs
  - crates/core/src/step.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Core API surface: constructors, must_use messages, named limits, doc placement
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->

<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
HttpCheck.url is a public ungated field while the other URL kinds refuse a wrong scheme at load (TASK-0237). 46 bare must_use attributes carry no message (TASK-0250). The doc comment that describes compare() is attached to MAX_SHOWN (TASK-0256). Limits pinned to external systems are repeated as literals in error text and docs (TASK-0259).
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Overlaps: TASK-0299 (crates/core/src/check/database.rs, crates/core/src/check/http.rs, crates/core/src/check/mqtt.rs, crates/core/src/check/push.rs, crates/core/src/check/redact.rs, crates/core/src/check/snmp.rs, crates/core/src/check/websocket.rs)

Branch: code-review/TASK-0300
Worktree: /Users/rsvaleri/projects/.wave-TASK-0300

<!-- SECTION:NOTES:END -->
