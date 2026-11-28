---
id: TASK-0013
title: 'core: domain types (Monitor, Check, Assertion, Health, Outcome) with serde'
status: To Do
assignee: []
created_date: '2026-11-28 20:48'
labels:
  - phase-1
  - core
dependencies:
  - TASK-0009
parent_task_id: 'TASK-0002'
modified_files:
  - crates/core/src/lib.rs
priority: high
ordinal: 1000
dedup_key: 'plan-p1-types'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Pure types in `crates/core`, no I/O. `Monitor { id, name, interval, retries, labels: BTreeMap<String,String>, source: Source(File|Ui), check }`. NOTE plan fix: drop `notify: Vec<NotifierId>` from Monitor; routing is label-based (Alertmanager model). `Check` enum: Http/Tcp/Dns/Ping/Push with their structs. `Assertion` enum, `StatusRange` parsing ("2xx", "200", "200-299"), `Interval` (humantime-ish via jiff). `Health`, `Outcome` (up/down + reason, latency, optional cert expiry), `Beat`. Serde shape must match the `valycheck.toml` example in the plan (`check = { http = {...} }`, `assert = [{ status = "2xx" }]`) with `deny_unknown_fields`.

This is the critical-path unblocker for most of phase 1: keep it small and land it first.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 The plan's TOML monitor example deserializes into `Monitor`
- [ ] #2 Unknown fields are rejected with a useful error
- [ ] #3 StatusRange/Interval parsing has unit tests incl. invalid input
<!-- AC:END -->
