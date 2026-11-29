---
id: TASK-0026
title: '/metrics and /metrics/monitors Prometheus endpoints'
status: To Do
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-29 11:05'
labels:
  - phase-1
  - metrics
dependencies:
  - TASK-0024
  - TASK-0023
parent_task_id: 'TASK-0002'
modified_files:
  - crates/web/src/metrics.rs
priority: medium
ordinal: 1000
dedup_key: 'plan-p1-metrics'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Pick one crate (prometheus-client recommended: typed, no global registry). `/metrics`: self metrics (check duration histogram by kind, scheduler lag, store latency, HTTP requests, notification send results — the last registered now, fed in phase 3). `/metrics/monitors`: per monitor labelled `monitor`, `kind` + user labels: `valycheck_monitor_up`, `valycheck_monitor_health{state=...}`, `valycheck_monitor_response_seconds`, `valycheck_monitor_cert_expiry_timestamp_seconds`, `valycheck_monitor_last_check_timestamp_seconds`. Sanitize user label names to the Prometheus charset and reject clashes with reserved labels at config validation.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 insta snapshot of both endpoints with fixed fake data
- [ ] #2 User labels are sanitized/validated
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
From TASK-0028: the auth guard treats /metrics and /metrics/* as public, and CSRF only checks mutating methods. Protection for a public bind: an optional bearer token (e.g. VALYCHECK_METRICS_TOKEN) checked in the metrics handlers, not the session guard.
<!-- SECTION:NOTES:END -->
