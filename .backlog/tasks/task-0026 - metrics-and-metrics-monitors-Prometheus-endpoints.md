---
id: TASK-0026
title: '/metrics and /metrics/monitors Prometheus endpoints'
status: Done
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-29 12:19'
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
- [x] #1 insta snapshot of both endpoints with fixed fake data
- [x] #2 User labels are sanitized/validated

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
From TASK-0028: the auth guard treats /metrics and /metrics/* as public, and CSRF only checks mutating methods. Protection for a public bind: an optional bearer token (e.g. VALYCHECK_METRICS_TOKEN) checked in the metrics handlers, not the session guard.

Landed in crates/web/src/metrics.rs (Metrics, /metrics, /metrics/monitors, HTTP tracking middleware), core (Check::kind, label_name, check_labels, RESERVED_LABELS), src/config.rs (validation via core::check_labels) and src/scheduler.rs (Scheduler::with_metrics; check duration, lag, append_beat latency). Snapshots: crates/web/src/metrics/snapshots. Deviations: store latency is timed by callers (append_beat in the scheduler, the /metrics/monitors scrape), not inside crates/store; 'state' joins the reserved labels since the health series uses it; notify keeps its own private check_kind and RESERVED_LABELS (a config test asserts notify's set is a subset of core's). Not done: the optional bearer token for /metrics (needs a setting and wiring; left to TASK-0027). /metrics/monitors does N+1 store reads per scrape (monitors, then state and latest beat each); a joined query can replace it if it matters. Recorded in plans/PLAN.md Decisions.

<!-- SECTION:NOTES:END -->
