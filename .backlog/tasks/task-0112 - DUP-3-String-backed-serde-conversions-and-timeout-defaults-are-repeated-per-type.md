---
id: TASK-0112
title: 'DUP-3: String-backed serde conversions and timeout defaults are repeated per type'
status: Done
assignee: []
created_date: '2026-12-01 19:50'
updated_date: '2026-12-01 22:25'
labels:
  - code-review-rust
  - duplication
dependencies: []
parent_task_id: 'TASK-0158'
modified_files:
  - crates/core/src/check.rs
  - crates/core/src/interval.rs
  - crates/core/src/assertion.rs
priority: low
ordinal: 1000
dedup_key: 'DUP-3:crates/core/src/check.rs:serde-string-conversions'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**:
- `impl TryFrom<String> for T { s.parse() }` + `impl From<T> for String`: `crates/core/src/interval.rs:57-63,75-79` (`Interval`), `crates/core/src/assertion.rs:141-147,164-168` (`StatusRange`), `crates/core/src/check.rs:746-758` (`ContainerName`), `crates/core/src/check.rs:828-840` (`DockerHost`), `crates/core/src/check.rs:965-977` (`Oid`)
- `pub const DEFAULT_TIMEOUT: Interval = Interval::from_secs(10)` plus a `const fn default_*_timeout()` shim: `crates/core/src/check.rs:135,152-154` (HTTP), `:318,325-327` (database, reused by Redis), `:404,437-439` (MQTT), `:490,512-514` (WebSocket), `:647,663-665` (SMTP)
- header-name-only Debug expression `headers.keys().map(|name| (name, "***")).collect::<BTreeMap<_, _>>()`: `crates/core/src/check.rs:144` and `:521`

**What**: Five types repeat the same ~12-line pair of conversions that exist only to back `#[serde(try_from = "String", into = "String")]`; five check kinds repeat the same 10-second default and serde shim; two Debug impls repeat the header-redaction expression.

**Why it matters**: DUP-3 flags 3+ occurrences of repeated `From`/`TryFrom` impls and similar patterns. The cost here is drift rather than volume: the 10 s default is stated five times (and documented five more), and a sixth text-backed type or check kind copies the block again. DUP-9 applies: a small `macro_rules!` for the serde-string pair and one shared default constant is enough; do not build a trait hierarchy for it.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 The `TryFrom<String>`/`From<T> for String` pair is generated once (one `macro_rules!` or helper) for the five types
- [x] #2 The 10-second default timeout has one definition that the per-kind `DEFAULT_TIMEOUT` constants and serde defaults refer to
- [x] #3 Header redaction in Debug is one shared helper used by `HttpCheck` and `WebSocketCheck`

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.03; parent link cleared at triage so the finding can join a wave.

Fixed in wave TASK-0158: serde_via_string! macro (crates/core/src/parse.rs) for Interval, StatusRange, ContainerName, DockerHost, Oid (and the new JsonPointer); one DEFAULT_TIMEOUT and default_timeout in check.rs that every kind refers to; header_names helper in check/redact.rs used by HttpCheck and WebSocketCheck.

<!-- SECTION:NOTES:END -->
