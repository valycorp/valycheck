---
id: TASK-0002
title: 'Phase 1: Core loop (checks, store, scheduler, config, metrics)'
status: To Do
assignee: []
created_date: '2026-11-28 20:48'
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
- [ ] #1 Fixture-server tests per kind: up / down / flapping / slow / retries give the expected transitions
- [ ] #2 Metrics snapshot test passes
<!-- AC:END -->
