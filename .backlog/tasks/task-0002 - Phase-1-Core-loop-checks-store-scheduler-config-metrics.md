---
id: TASK-0002
title: 'Phase 1: Core loop (checks, store, scheduler, config, metrics)'
status: Done
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-29 13:09'
labels:
  - phase-1
  - epic
dependencies: []
modified_files: []
priority: high
ordinal: 1000
dedup_key: 'plan-E1'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Umbrella for phase 1 of plans/PLAN.md: core types + `step`, all MVP check kinds (http, tcp, dns, ping, push), SQLite store, scheduler, `valycheck.toml` load/reload, `/metrics` and `/metrics/monitors`.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Fixture-server tests per kind: up / down / flapping / slow / retries give the expected transitions
- [x] #2 Metrics snapshot test passes

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
All phase-1 children (TASK-0013..0027) are Done. AC1: tests/e2e/kinds.rs runs the binary per kind against fixtures (http, tcp, dns, push: up/down/flapping/retries plus each kind's slow case where it has one; ping up, gated). AC2: crates/web/src/metrics/tests.rs own_metrics_snapshot and monitors snapshot (insta).
<!-- SECTION:NOTES:END -->
