---
id: TASK-0332
title: 'CL-3: an empty body_contains always passes and an empty body_not_contains can never pass, both accepted at load'
status: Done
assignee: []
created_date: '2026-12-12 17:26'
updated_date: '2026-12-12 23:33'
labels:
  - code-review-rust
  - readability
dependencies: []
parent_task_id: 'TASK-0360'
modified_files:
  - crates/core/src/assertion.rs
  - crates/core/src/assert.rs
priority: low
ordinal: 1000
dedup_key: 'CL-3:crates/core/src/assertion.rs:Assertion'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/core/src/assertion.rs:19-22` (`Assertion::BodyContains(String)`, `BodyNotContains(String)`), `crates/core/src/assert.rs:138-141` (`contains`)

**What**: `contains` returns `true` for an empty needle (`needle.is_empty() || ...`). So `{ body_contains = "" }` asserts nothing, and `{ body_not_contains = "" }` fails on every response with the reason `body contains ""`. Both deserialize: the variants hold a bare `String`. The empty `BodyContains` case is pinned by a test (`assert.rs:370`); the `BodyNotContains("")` case has none. The web form drops blank assertion rows, so only `valycheck.toml` and stored rows can carry one.

**Why it matters**: A monitor with `body_not_contains = ""` loads cleanly and is then permanently Down with a reason that does not point at the configuration. The precondition "the text is not empty" is implicit; the other assertion payloads (`StatusRange`, `JsonPointer`, `Interval`) carry their rules in their types.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 An empty body_contains or body_not_contains text is refused at load with an error naming the assertion, or the chosen meaning of an empty text is documented on both variants and body_not_contains = "" no longer fails every response
- [x] #2 A test covers the empty-text case for both variants

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0327.03; parent link cleared at triage so the wave can own it.

Chose refusal at load: Assertion::BodyContains/BodyNotContains deserialize through deserialize_with helpers that refuse an empty text with "body_contains text must not be empty" / "body_not_contains ...". Variants document it. Test an_empty_body_text_is_refused_at_load covers both variants from TOML and JSON.

<!-- SECTION:NOTES:END -->
