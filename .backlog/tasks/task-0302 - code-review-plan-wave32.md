---
id: TASK-0302
title: 'code-review-plan-wave32'
status: Done
assignee: []
created_date: '2026-12-05 20:30'
updated_date: '2026-12-06 09:52'
labels:
  - code-review-wave
dependencies:
  - TASK-0264
  - TASK-0265
  - TASK-0269
  - TASK-0274
  - TASK-0275
  - TASK-0276
  - TASK-0277
  - TASK-0278
modified_files:
  - crates/checks/src/dns.rs
  - crates/checks/src/docker.rs
  - crates/checks/src/http.rs
  - crates/checks/src/lib.rs
  - crates/checks/src/mqtt.rs
  - crates/checks/src/redis.rs
  - crates/checks/src/smtp.rs
  - crates/checks/src/tls.rs
  - crates/checks/src/websocket.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Checks: test coverage and the shared TLS fixture
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->

<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
Missing and weak tests in the checks crate. silent_server_times_out accepts any down outcome (TASK-0264). URL-credential tests in redis and mqtt discard the outcome (TASK-0265). The self-signed TLS fixture is built in four places, filed twice as TASK-0269 (READ-6) and TASK-0274 (TEST-4): they describe the same duplication, so fix it once and close the other. Untested limits and error arms: MQTT size limit and short packets (TASK-0275), Docker body cap (TASK-0276), WebSocket message cap (TASK-0277), SMTP reply line cap (TASK-0278).
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Overlaps: TASK-0299 (crates/checks/src/docker.rs); TASK-0301 (crates/checks/src/dns.rs, crates/checks/src/http.rs, crates/checks/src/lib.rs, crates/checks/src/mqtt.rs, crates/checks/src/tls.rs)

Branch: code-review/TASK-0302
Worktree: /Users/rsvaleri/projects/.wave-TASK-0302

<!-- SECTION:NOTES:END -->
