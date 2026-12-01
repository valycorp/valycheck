---
id: TASK-0067
title: 'DUP-2: URL-to-target parsing and connect-then-TLS session are written three times (redis, mqtt, websocket)'
status: Done
assignee: []
created_date: '2026-12-01 19:49'
updated_date: '2026-12-01 22:29'
labels:
  - code-review-rust
  - duplication
dependencies: []
parent_task_id: 'TASK-0154'
modified_files:
  - crates/checks/src/redis.rs
  - crates/checks/src/mqtt.rs
  - crates/checks/src/websocket.rs
priority: low
ordinal: 1000
dedup_key: 'DUP-2:crates/checks/src/redis.rs:target'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/checks/src/redis.rs:56-85`, `crates/checks/src/mqtt.rs:92-117`, `crates/checks/src/websocket.rs:89-100`; sessions at `crates/checks/src/redis.rs:89-104`, `crates/checks/src/mqtt.rs:120-135`, `crates/checks/src/websocket.rs:104-130`

**What**: Each of the three checks has a private `Target` struct and a `target(url: &str) -> Result<Target, String>` with the same skeleton: `Url::parse(..).map_err(|e| e.to_string())`, a two-arm scheme match yielding the TLS flag with the same "the scheme must be X or Y, not {other}" error, `url.host_str().filter(|h| !h.is_empty()).ok_or("no host")`, `host.trim_start_matches('[').trim_end_matches(']')`, and (redis, mqtt) an identical `decode` closure over `percent_decode_str(..).decode_utf8()`. The `session` functions repeat the same shape too: format `addr`, `TcpStream::connect((host, port))` with "connecting to {addr} failed: {e}", branch on `target.tls`, `tls::connect`, record `tls::expiry`, hand the stream on.

**Why it matters**: Three functions differing only in scheme names and default ports (DUP-2). The IPv6 bracket trimming and percent-decoding are exactly the details that get fixed in one copy only; a fourth URL-configured check would copy them again.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 One shared helper parses a check URL into scheme-derived TLS flag, bracket-free host, port (with a caller-supplied default) and percent-decoded credentials; redis, mqtt and websocket use it
- [x] #2 The TCP connect plus optional TLS upgrade plus certificate-expiry capture exists once and is reused by the redis and mqtt sessions
- [x] #3 The existing urls_parse_into_targets tests keep passing for all three checks

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.02; parent link cleared at triage so the finding can join a wave.

New crate::endpoint module: Endpoint::parse(url, Schemes) yields the TLS flag, bracket-free host, port with caller default, and percent-decoded username()/password(); Endpoint::connect does TCP + optional TLS + expiry once. redis, mqtt and websocket use both. urls_parse_into_targets tests pass for all three (adapted to the endpoint field and to_string on errors; strings unchanged).

<!-- SECTION:NOTES:END -->
