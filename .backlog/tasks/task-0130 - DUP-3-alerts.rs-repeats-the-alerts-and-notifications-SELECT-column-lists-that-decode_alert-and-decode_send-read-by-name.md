---
id: TASK-0130
title: 'DUP-3: alerts.rs repeats the alerts and notifications SELECT column lists that decode_alert and decode_send read by name'
status: Done
assignee: []
created_date: '2026-12-01 19:50'
updated_date: '2026-12-01 22:33'
labels:
  - code-review-rust
  - duplication
dependencies: []
parent_task_id: 'TASK-0159'
modified_files:
  - crates/store/src/alerts.rs
priority: low
ordinal: 1000
dedup_key: 'DUP-3:crates/store/src/alerts.rs:Store::open_alerts'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/store/src/alerts.rs:127`, `:141`, `:209`, `:229` (`SELECT monitor_id, fingerprint, labels, annotations, started_at, ended_at FROM alerts`); `:195`, `:249` (`SELECT receiver, group_key, at, firing, resolved, error FROM notifications`)

**What**: Four queries spell out the same alert column list and two the same notification list. `decode_alert` / `decode_send` look the columns up by name at run time, so each list is an unchecked contract with its decoder. The same pattern appears at smaller scale in `tokens.rs:169,181`, `monitors.rs:156,175`, and between `beats.rs:80` and `rollup.rs:259` (both feed `beats::decode`).

**Why it matters**: Adding a column to a decoder means finding every list; a missed one compiles and fails only when that query runs, as a `ColumnNotFound` database error. The `per_level!` macro in `rollup.rs` already shows how the crate builds static SQL from shared pieces.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Each decoder's column list is defined once next to the decoder (a `const` or `concat!`-based macro) and every query that feeds it uses that definition
- [x] #2 No query text changes on the wire; the store suite passes on both backends

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.05; parent link cleared at triage so the finding can join a wave.

select_alerts! and select_sends! (concat!-based) beside decode_alert/decode_send hold the column lists; every feeding query uses them; the produced SQL strings are byte-identical to before. Store suite passed on both backends.

<!-- SECTION:NOTES:END -->
