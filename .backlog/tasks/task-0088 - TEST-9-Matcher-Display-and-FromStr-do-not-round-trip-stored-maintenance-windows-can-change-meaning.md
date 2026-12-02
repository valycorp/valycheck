---
id: TASK-0088
title: 'TEST-9: Matcher Display and FromStr do not round-trip; stored maintenance windows can change meaning'
status: Done
assignee: []
created_date: '2026-12-01 19:49'
updated_date: '2026-12-01 22:39'
labels:
  - code-review-rust
  - test
dependencies: []
parent_task_id: 'TASK-0157'
modified_files:
  - crates/notify/src/route.rs
  - crates/notify/src/maintenance.rs
priority: medium
ordinal: 1000
dedup_key: 'TEST-9:crates/notify/src/route.rs:Matcher'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/notify/src/route.rs:71-102` (`Display`, `FromStr`), consumed at `crates/notify/src/maintenance.rs:92-96` (`Window::from_stored`)

**What**: `Display` writes the value with Rust's `{:?}` (`write!(f, "{}{op}{:?}", self.name, self.value)`), which escapes `"`, `\` and control characters. `FromStr` only strips one pair of surrounding double quotes and never unescapes. The web UI stores a window's matchers as `matcher.to_string()` (`crates/web/src/maintenance.rs:96`) and `Window::from_stored` parses them back, so:
- value `a"b` -> stored `team="a\"b"` -> restored value `a\"b`
- value `C:\x` -> stored `p="C:\\x"` -> restored value `C:\\x`
The restored matcher no longer matches the label it was written for. Two more parser gaps in the same function: `split_once("!=")` runs before `split_once('=')`, so an equality whose value contains `!=` (`q = "a!=b"`) is split in the wrong place and rejected as an invalid label name; and any `=~`/`!~` anywhere in the string, including inside a quoted value, is rejected as a regular expression.

**Why it matters**: A window added in the web UI covers its monitors until the next restart and then silently stops (or the reverse for `!=`), so alerts fire during planned maintenance. No test covers the round trip; the existing tests use values with no special characters. TEST-9 names parser round-trips as the place for a property test, which would have found all three.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 `matcher.to_string().parse::<Matcher>() == Ok(matcher)` for every `Matcher` with a valid label name, including values containing `"`, `\`, `=`, `!=`, `=~` and non-ASCII text
- [x] #2 The operator is located before the value is examined, so quoted values may contain `!=`, `=~` and `!~`
- [x] #3 A proptest (the workspace already has `proptest`) asserts the round trip, and a unit test covers `Window::from_stored` with a quoted value containing a quote

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.04; parent link cleared at triage so the finding can join a wave.

Wave TASK-0157: Matcher Display quotes and escapes the value with the crate-owned write_quoted; FromStr locates the operator (first = ! ~) before the value and unescapes quoted values (also reads legacy {:?} escapes). proptest round trip in route.rs; Window::from_stored unit test with a quoted quote.

<!-- SECTION:NOTES:END -->
