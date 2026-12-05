---
id: TASK-0200
title: 'SEC-33: SNMP down reason quotes the agent''s OID with no size cap'
status: To Do
assignee: []
created_date: '2026-12-04 23:48'
updated_date: '2026-12-05 10:16'
labels:
  - code-review-rust
  - sec
dependencies: []
parent_task_id: 'TASK-0230'
modified_files:
  - crates/checks/src/snmp.rs
priority: low
ordinal: 1000
dedup_key: 'SEC-33:crates/checks/src/snmp.rs:response'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/checks/src/snmp.rs:212 (rendered at crates/checks/src/snmp.rs:132)`

**What**: When the response's varbind names another object, `response` returns `Error::OtherObject(dotted(&answered))`, and its `Display` puts the whole dotted OID into the down reason. `answered` is decoded from the agent's datagram, which is read up to `MAX_DATAGRAM` (65 535 bytes): an OID content of that size decodes to tens of thousands of arcs and a reason well over 100 KB. The rest of the crate caps quoted server text (`docker::MAX_MESSAGE`, `websocket::MAX_SHOWN`, `smtp::MAX_LINE`, `redis::MAX_REPLY`); nothing downstream truncates a reason.

**Why it matters**: The reason is stored with each check result and sent in notifications; a broken or hostile agent chooses how large each stored row and alert body is, on every run of the check.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 The OID quoted by `Error::OtherObject` is cut to a named maximum (arcs or bytes), or an oversized OID is rejected as `Error::Malformed` before it is rendered
- [ ] #2 A test feeds `response` a datagram whose varbind OID is far longer than the cap and asserts the error text is bounded
<!-- AC:END -->
