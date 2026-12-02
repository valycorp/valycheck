---
id: TASK-0106
title: 'READ-7: Check::check_rules ends in a `_ => Ok(())` arm over the crate''s own enum'
status: Done
assignee: []
created_date: '2026-12-01 19:50'
updated_date: '2026-12-01 22:25'
labels:
  - code-review-rust
  - readability
dependencies: []
parent_task_id: 'TASK-0158'
modified_files:
  - crates/core/src/check.rs
priority: low
ordinal: 1000
dedup_key: 'READ-7:crates/core/src/check.rs:Check::check_rules'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/core/src/check.rs:79-92` (wildcard at `:90`)

**What**: `Check::check_rules` matches six of the thirteen `Check` variants and sends the rest (`Http`, `Tcp`, `Dns`, `Ping`, `Push`, `Docker`, `Snmp`) through `_ => Ok(())`. `Check` is owned by this crate, and `Check::kind` thirty lines above is written exhaustively.

**Why it matters**: READ-7: on an enum the crate owns, prefer no `_` arm so a new variant is a compile error at every `match` that must decide about it. This function is the single validation gate both the config loader and the web form rely on; the next check kind added will silently get "no rules" here. It also hides that today's rule-less kinds were a decision: for example an HTTP check's URL scheme is not checked while database, Redis, MQTT and WebSocket URLs are.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 The `match` in `Check::check_rules` names every variant (rule-less ones grouped in one explicit `|` arm) with no `_` arm
- [x] #2 Adding a variant to `Check` fails to compile until `check_rules` handles it

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.03; parent link cleared at triage so the finding can join a wave.

Fixed in wave TASK-0158: Check::check_rules names every variant, rule-less kinds in one explicit | arm, no wildcard.

<!-- SECTION:NOTES:END -->
