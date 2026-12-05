---
id: TASK-0231
title: 'SEC-33: Expectation down reasons quote the remote value with no size cap'
status: Triage
assignee: []
created_date: '2026-12-05 10:30'
labels:
  - code-review-rust
  - sec
dependencies: []
modified_files:
  - crates/core/src/assert.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/core/src/assert.rs:157`

**What**: `compare` builds the down reason as `"{subject} is {actual}, expected {symbol} {expected}"`, rendering the whole `actual` value. For an SNMP expectation `actual` is the agent's value (an OCTET STRING or OID up to the 65 535-byte datagram, hex-doubled for binary), and for an HTTP JSON pointer assertion it is whatever the response body holds at the pointer (an arbitrarily large string, array or object). Neither `compare` nor anything downstream caps a reason, while the checks crate caps every other quote of remote text (dns/snmp `MAX_SHOWN*`, `docker::MAX_MESSAGE`, `websocket::MAX_SHOWN`).

**Why it matters**: The reason is stored with each check result and sent in notifications; the remote agent or server chooses how large each row and alert body is, on every run of a failing check.

**Origin**: discovered during TASK-0230 while fixing TASK-0200.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 The actual value quoted by compare's down reason is cut to a named maximum at a character boundary, marked as cut when it is
- [ ] #2 A test with an oversized actual value (SNMP and JSON pointer) asserts the reason's length is bounded
<!-- AC:END -->
