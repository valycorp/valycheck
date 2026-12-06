---
id: TASK-0299
title: 'code-review-plan-wave29'
status: Done
assignee: []
created_date: '2026-12-05 20:30'
updated_date: '2026-12-06 10:09'
labels:
  - code-review-wave
dependencies:
  - TASK-0235
  - TASK-0244
  - TASK-0245
  - TASK-0267
modified_files:
  - crates/checks/src/docker.rs
  - crates/core/src/check/database.rs
  - crates/core/src/check/http.rs
  - crates/core/src/check/mqtt.rs
  - crates/core/src/check/push.rs
  - crates/core/src/check/redact.rs
  - crates/core/src/check/snmp.rs
  - crates/core/src/check/websocket.rs
  - src/config.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Secrets: redaction, Debug and Serialize
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->

<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
One concern across three crates: what a secret-bearing value prints and serializes. redact_url shows query secrets under keys outside its exact-match list (TASK-0235). Secret-bearing check types in core derive Clone and Serialize on plain String fields (TASK-0244). Secret in the root derives Clone and holds the metrics token in a plain String that is never zeroized (TASK-0245). docker::Answer derives Debug over a body that holds the container environment (TASK-0267). TASK-0244 and TASK-0245 both propose a secret newtype and should be decided together.
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Overlaps: TASK-0297 (src/config.rs); TASK-0300 (crates/core/src/check/database.rs, crates/core/src/check/http.rs, crates/core/src/check/mqtt.rs, crates/core/src/check/push.rs, crates/core/src/check/redact.rs, crates/core/src/check/snmp.rs, crates/core/src/check/websocket.rs); TASK-0302 (crates/checks/src/docker.rs)

Branch: code-review/TASK-0299
Worktree: /Users/rsvaleri/projects/.wave-TASK-0299

<!-- SECTION:NOTES:END -->
