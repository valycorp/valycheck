---
id: TASK-0108
title: 'API-2: Assertion::JsonPointer accepts any string as its pointer'
status: Done
assignee: []
created_date: '2026-12-01 19:50'
updated_date: '2026-12-01 22:25'
labels:
  - code-review-rust
  - api-design
dependencies: []
parent_task_id: 'TASK-0158'
modified_files:
  - crates/core/src/assertion.rs
  - crates/core/src/assert.rs
priority: low
ordinal: 1000
dedup_key: 'API-2:crates/core/src/assertion.rs:Assertion::JsonPointer'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/core/src/assertion.rs:25-33` (field), `crates/core/src/assert.rs:114-118` (use)

**What**: `Assertion::JsonPointer { pointer: String, .. }` is deserialized with no check that the text is an RFC 6901 pointer (empty, or starting with `/`, with `~` only as `~0`/`~1`). `serde_json::Value::pointer` returns `None` for anything else, so `{ json_pointer = { pointer = "status", value = "ok" } }` (missing leading slash, the most likely typo) loads cleanly from `valycheck.toml` and from the web form (`crates/web/src/manage/form.rs:653` only trims) and then fails every check forever with `no JSON value at status`. Every other text-shaped field with a grammar in this crate (`StatusRange`, `Interval`, `Oid`, `ContainerName`, `DockerHost`) is a validated newtype with `#[serde(try_from = "String")]` and a `ParseError` that names the fix.

**Why it matters**: API-2: a domain narrower than its representation should be a newtype with a fallible constructor routed through serde, so a malformed value fails at parse time with an error naming the field rather than surfacing later as a monitor that is permanently down.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 The pointer is a validated type (e.g. `JsonPointer`) with `FromStr`/`#[serde(try_from = "String", into = "String")]` rejecting text that is neither empty nor `/`-prefixed, or containing a `~` not followed by `0` or `1`
- [x] #2 The `ParseError` says what was expected (e.g. `expected a JSON pointer such as "/data/status"`)
- [x] #3 Config and web-form tests cover a pointer without a leading slash being rejected at load time

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.03; parent link cleared at triage so the finding can join a wave.

Fixed in wave TASK-0158: JsonPointer newtype (crates/core/src/assertion.rs) with RFC 6901 validation and serde try_from/into String. Load-time rejection tested in crates/core/src/monitor.rs (a_json_pointer_without_a_leading_slash_is_rejected_at_load_time) and in the web form (a_json_pointer_without_a_leading_slash_is_refused).

<!-- SECTION:NOTES:END -->
