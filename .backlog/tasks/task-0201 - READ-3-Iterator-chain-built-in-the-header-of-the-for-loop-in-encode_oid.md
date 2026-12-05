---
id: TASK-0201
title: 'READ-3: Iterator chain built in the header of the for loop in encode_oid'
status: Done
assignee: []
created_date: '2026-12-04 23:48'
updated_date: '2026-12-05 10:30'
labels:
  - code-review-rust
  - read
dependencies: []
parent_task_id: 'TASK-0230'
modified_files:
  - crates/checks/src/snmp.rs
priority: low
ordinal: 1000
dedup_key: 'READ-3:crates/checks/src/snmp.rs:encode_oid'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/checks/src/snmp.rs:283`

**What**: `for arc in std::iter::once(first).chain(rest.iter().copied().map(u64::from)) {` builds a four-combinator chain inside the `for` header. READ-3 names this shape as a finding regardless of chain length: the chain should be bound to a `let` whose name says what is iterated (the subidentifiers: the first two arcs folded into one, then the rest).

**Why it matters**: The header hides the one non-obvious step of BER OID encoding (the first two arcs become a single subidentifier) inside loop plumbing; a named binding documents it and keeps the loop header readable.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 The chain is bound to a named `let` (for example `subidentifiers`) before the loop, and the `for` header iterates that binding
- [x] #2 `oids_round_trip_through_ber` and `any_oid_round_trips` are unchanged

<!-- AC:END -->
