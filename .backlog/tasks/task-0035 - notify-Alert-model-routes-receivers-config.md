---
id: TASK-0035
title: 'notify: Alert model, routes, receivers config'
status: Done
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-29 11:04'
labels:
  - phase-3
  - notify
dependencies:
  - TASK-0014
  - TASK-0022
parent_task_id: 'TASK-0004'
modified_files:
  - crates/notify/src/lib.rs
  - crates/notify/src/route.rs
  - src/config.rs
priority: high
ordinal: 1000
dedup_key: 'plan-p3-model'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
In `crates/notify`: `Alert { labels, annotations, state: Firing|Resolved, started_at, ended_at, fingerprint }` from a core `Transition` + monitor labels (`alertname`, `monitor`, `kind`). Route tree: label matchers (=, !=, =~ optional), first match wins, `continue = true`, `group_by`, `group_wait`, `group_interval`, `repeat`. `enum Receiver { Email, Webhook, Alertmanager }` config types. Extend `valycheck.toml` parsing for `[[receiver]]`/`[[route]]` with validation (route references an existing receiver, durations sane).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 The plan's TOML example (receiver + route) parses and validates
- [x] #2 Route matching table tests incl. continue and default route
- [x] #3 Fingerprint stable across restarts

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
From TASK-0014 (PR #8): a Transition is any change between Up, Pending and Down (Pending attempt increments are not). Alerts should fire on a transition to Down and resolve on one from Down; Up->Pending->Up must not notify.

From CodeRabbit on PR #8 (declined there as out of scope for core::step): when a monitor is Down with an open alert and then enters Maintenance or Paused, step emits no Transition, and leaving restarts it from Up, so the open alert would never resolve. The alerting side must reconcile: resolve (or suppress) open alerts when a monitor enters Maintenance/Paused or is removed.

Landed in crates/notify (alert.rs, route.rs, receiver.rs, lib.rs) and src/config.rs. Alert (private fields, accessors): labels = monitor labels + alertname=MonitorDown, monitor, kind; annotations {summary}; state derived from ended_at; fingerprint computed from labels at construction. Change::of(&Transition) fires on to Down, resolves on from Down; on_transition(monitor, transition, open) returns the new/resolved alert (None for Up/Pending, a second fire, or a resolve with nothing open). Fingerprint = Prometheus FNV-1a label-set fingerprint, tested against Prometheus' own vectors plus a pinned constant for a real alert. Routes: match table (=) and matchers strings (= and !=; =~ rejected with a clear error), nested [[route.routes]] with inheritance, continue, defaults per Alertmanager except group_by = [alertname, monitor]; validation: receiver exists/resolvable, label names Prometheus-style, timings at least 1s, repeat at least group_interval. Receivers: Email { to }, Webhook { url }, Alertmanager { url } with exactly one kind per [[receiver]]. Config: reserved labels rejected on monitors; --check-config prints receivers and route count. Maintenance/Paused/removed reconciliation not done here: Alert::resolve(at) is public for TASK-0036/0050 to call. Recorded in plans/PLAN.md Decisions.

<!-- SECTION:NOTES:END -->
