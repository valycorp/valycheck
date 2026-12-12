---
id: TASK-0341
title: 'DUP-2: three helpers cut text for a down reason, each with its own unit, limit and marker'
status: To Do
assignee: []
created_date: '2026-12-12 17:27'
updated_date: '2026-12-12 17:47'
labels:
  - code-review-rust
  - duplication
dependencies: []
parent_task_id: 'TASK-0361'
modified_files:
  - crates/checks/src/docker.rs
  - crates/checks/src/dns.rs
  - crates/checks/src/websocket.rs
priority: low
ordinal: 1000
dedup_key: 'DUP-2:crates/checks/src/docker.rs:truncate'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/checks/src/docker.rs:182-184` (`truncate`), `crates/checks/src/dns.rs:131-137` (`shown`), `crates/checks/src/websocket.rs:170-175` (`shown`)

**What**: Three functions do the same job, bounding server-chosen text before it goes into a down reason, and differ only in details:

- `docker::truncate`: 256 bytes at a char boundary, **no marker** that the text was cut
- `dns::shown`: 256 bytes at a char boundary, `…` appended when cut
- `websocket::shown`: 100 characters, `…` appended when cut

So a Docker message or state cut at 256 bytes reads as if it were complete, while the DNS and WebSocket reasons say they were cut.

**Why it matters**: Three near-identical functions (DUP-2) that have already drifted: the next check that quotes server text has three precedents to copy, and one of them hides the truncation from the admin.

<!-- scan confidence: candidates to inspect -->
DUP-9 applies: if the units are meant to differ, the minimum is making `docker::truncate` mark its cut.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 One crate-level helper cuts text to a limit at a character boundary and marks the cut
- [ ] #2 docker.rs, dns.rs and websocket.rs use it, each with its own limit constant
- [ ] #3 A Docker message longer than the limit is marked as cut in the down reason, with a test
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0327.02; parent link cleared at triage so the wave can own it.
<!-- SECTION:NOTES:END -->
