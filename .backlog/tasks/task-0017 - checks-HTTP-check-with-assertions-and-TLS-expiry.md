---
id: TASK-0017
title: 'checks: HTTP check with assertions and TLS expiry'
status: To Do
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-28 22:36'
labels:
  - phase-1
  - checks
dependencies:
  - TASK-0013
  - TASK-0015
parent_task_id: 'TASK-0002'
modified_files:
  - crates/checks/src/http.rs
priority: high
ordinal: 1000
dedup_key: 'plan-p1-http'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
`checks::run` for `Check::Http` with reqwest (rustls): method, url, headers, timeout, TLS policy (verify / ignore), redirects. Capture peer certificate not_after for `CertExpiresAfter` and for `valycheck_monitor_cert_expiry_timestamp_seconds`. Body read capped (size limit). Maps to `Outcome` via core assertions.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Fixture-server tests (axum on 127.0.0.1:0): up, down (5xx), slow (timeout), body/json assertions
- [ ] #2 TLS test with a self-signed rcgen cert: expiry captured, verify policy honoured
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
From TASK-0015 (PR #8) and TASK-0018 (PR #9): fill core HttpResponse { status, body, elapsed, cert_expires_at } and call Assertion first_failure(&assertions, &response, now). checks::run currently returns a Down "not implemented yet" outcome for Http; replace it.
<!-- SECTION:NOTES:END -->
