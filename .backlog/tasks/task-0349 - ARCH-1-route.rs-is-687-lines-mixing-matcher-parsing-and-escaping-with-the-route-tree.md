---
id: TASK-0349
title: 'ARCH-1: route.rs is 687 lines mixing matcher parsing and escaping with the route tree'
status: To Do
assignee: []
created_date: '2026-12-12 17:28'
updated_date: '2026-12-12 17:47'
labels:
  - code-review-rust
  - architecture
dependencies: []
parent_task_id: 'TASK-0362'
modified_files:
  - crates/notify/src/route.rs
priority: low
ordinal: 1000
dedup_key: 'ARCH-1:crates/notify/src/route.rs:module'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/notify/src/route.rs:1`

**What**: The module is 687 lines of production code before its test module (960 in all), over ARCH-1's 500-line flag, and holds two concerns: label matchers (`MatchOp`, `Matcher`, `MatcherError`, `LabelNameError`, `FromStr`, `write_quoted`, `unescape`, `unicode_escape`) and the route tree (`AlertingError`, `Timing`, `RouteDef`, `Route`, `RouteTree`, `build`, `walk`, `check_timing`). The matcher half is used on its own by `maintenance.rs` (window matchers) and `group.rs` (`write_quoted` for group keys).

**Why it matters**: The matcher text format is a stored format (window matchers, group keys) with its own compatibility rules; keeping it inside the routing module hides that it is shared, and makes `group.rs` and `maintenance.rs` depend on `route` for something that is not routing.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 `Matcher`, its errors, parsing and the quoting helpers live in their own module (for example `matcher.rs`) with their tests, re-exported so the public paths in lib.rs do not change
- [ ] #2 `group.rs` and `maintenance.rs` import the matcher and quoting items from that module, not from `route`
- [ ] #3 route.rs is under 500 lines of production code
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0327.04; parent link cleared at triage so the wave can own it.
<!-- SECTION:NOTES:END -->
