---
id: TASK-0114
title: 'TEST-2: every_check_kind_and_assertion_deserializes covers 6 of 13 check kinds'
status: Done
assignee: []
created_date: '2026-12-01 19:50'
updated_date: '2026-12-01 22:25'
labels:
  - code-review-rust
  - test-quality
dependencies: []
parent_task_id: 'TASK-0158'
modified_files:
  - crates/core/src/monitor.rs
priority: low
ordinal: 1000
dedup_key: 'TEST-2:crates/core/src/monitor.rs:every_check_kind_and_assertion_deserializes'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/core/src/monitor.rs:256-340`

**What**: The fixture is documented as "One monitor of every check kind, and every assertion kind" and the test is named `every_check_kind_and_assertion_deserializes`, but `EVERY_KIND` holds only http, tcp, dns, ping, push and docker. Postgres, mysql, redis, smtp, snmp, mqtt and websocket were added to `Check` later and are absent, as is the `body_contains` assertion (5 of 6 kinds). The slice pattern at `:306-313` pins exactly six elements, so nothing fails when a kind is added.

**Why it matters**: TEST-2: the name must encode the scenario actually tested. The name and doc claim an exhaustiveness guarantee the test stopped providing seven check kinds ago; a reader adding a kind trusts it. (The missing kinds do have deserialization tests in `crates/core/src/check.rs`, so this is a misleading-name/coverage-claim issue, not missing coverage.)
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Either the fixture includes all thirteen kinds and all six assertion kinds, with a guard that fails when `Check` gains a variant (e.g. an exhaustive `match` over `Check::kind`), or the test and doc comment are renamed to the kinds they cover
- [x] #2 No duplicated assertions with the per-kind tests in `check.rs` beyond what the chosen scope needs

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.03; parent link cleared at triage so the finding can join a wave.

Fixed in wave TASK-0158: EVERY_KIND has all 13 check kinds and all 6 assertion kinds; kind_index/assertion_index match exhaustively so a new variant fails to compile until added. Per-kind assertions not duplicated.

<!-- SECTION:NOTES:END -->
