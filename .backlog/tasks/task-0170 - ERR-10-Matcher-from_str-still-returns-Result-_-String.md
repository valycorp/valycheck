---
id: TASK-0170
title: 'ERR-10: Matcher::from_str still returns Result<_, String>'
status: Done
assignee: []
created_date: '2026-12-01 22:39'
updated_date: '2026-12-02 20:01'
labels:
  - code-review-rust
  - err
dependencies: []
parent_task_id: 'TASK-0175'
modified_files:
  - crates/notify/src/route.rs
  - crates/notify/src/maintenance.rs
  - crates/web/src/maintenance.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/notify/src/route.rs:131`

**What**: `impl FromStr for Matcher` (and the serde-only `TryFrom<String>` impls of `Matcher`, `HttpUrl`, `Headers`, `Retries`, `Template` aside) still reports failure as `String`. TASK-0072 moved the send path and the config constructors to typed errors and TASK-0087 added `Matcher::new` returning `LabelNameError`, but the parser callers use directly (`crates/web/src/maintenance.rs`, `crates/web/src/views/monitors.rs`, `Window::from_stored` via `WindowError::Matcher(String)`) still get text.

**Why it matters**: ERR-10. Callers cannot tell a regex operator from a missing operator from a bad label name without parsing the message.

**Origin**: discovered during TASK-0157 while fixing TASK-0072.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Matcher's FromStr returns a typed error with variants for a missing operator, a regex operator and an invalid label name, and WindowError::Matcher carries it

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Added route::MatcherError (MissingOperator, Regex, LabelName{input, error: LabelNameError}), returned by Matcher's FromStr and TryFrom<String>; WindowError::Matcher now carries it. Messages are unchanged. web list::view returns MatcherError; web maintenance form converts it to its flash text at the boundary. Tests assert each variant.
<!-- SECTION:NOTES:END -->
