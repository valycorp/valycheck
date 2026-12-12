---
id: TASK-0328
title: 'SEC-11: HTTP and WebSocket header names and values are not checked at load, so a typo becomes a Down beat'
status: To Do
assignee: []
created_date: '2026-12-12 17:26'
updated_date: '2026-12-12 17:47'
labels:
  - code-review-rust
  - security
dependencies: []
parent_task_id: 'TASK-0360'
modified_files:
  - crates/core/src/check/http.rs
  - crates/core/src/check/websocket.rs
priority: medium
ordinal: 1000
dedup_key: 'SEC-11:crates/core/src/check/http.rs:HttpCheck'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/core/src/check/http.rs:27` (`pub headers: BTreeMap<String, String>`), `crates/core/src/check/websocket.rs:60-72` (`WebSocketCheck::new`)

**What**: `HttpCheck.headers` is a public map with no rule at all, and `WebSocketCheck::new` only refuses the four handshake headers. Neither checks that a name is an HTTP token or that a value is free of CR, LF and NUL. `headers = { "bad header" = "x" }` in `valycheck.toml` deserializes, is stored, and is only refused when the check runs: `crates/checks/src/http.rs:290` (`HeaderName::try_from`) turns it into a failed check whose reason is `invalid header name "bad header"` (pinned by the tests at `crates/checks/src/http.rs:479` and `crates/checks/src/websocket.rs:357`). The web form (`pairs` in `crates/web/src/manage/form.rs:761`) does not check names or values either.

**Why it matters**: `Check`'s docs promise that a value breaking a kind's rules cannot be built, and AGENTS.md principle 3 says configuration is parsed into types once, at the edge. Here a configuration mistake passes startup and is then reported as an outage of the monitored service: the monitor goes Pending then Down and alerts fire, on every interval, for a server that was never contacted.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 HttpCheck and WebSocketCheck refuse, at construction and at deserialization, a header name that is not an RFC 9110 token and a value holding CR, LF or NUL, with a RuleError naming the header and never its value
- [ ] #2 HttpCheck.headers can no longer be set to an unchecked map from outside the crate (private field with a checked setter or constructor, as WebSocketCheck has)
- [ ] #3 Tests cover a refused name and a refused value for both kinds from TOML and JSON, and that the error does not quote the value
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0327.03; parent link cleared at triage so the wave can own it.
<!-- SECTION:NOTES:END -->
