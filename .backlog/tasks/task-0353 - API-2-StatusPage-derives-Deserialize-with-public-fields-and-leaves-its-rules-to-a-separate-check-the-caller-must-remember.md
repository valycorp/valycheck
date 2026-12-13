---
id: TASK-0353
title: 'API-2: StatusPage derives Deserialize with public fields and leaves its rules to a separate check() the caller must remember'
status: Done
assignee: []
created_date: '2026-12-12 17:31'
updated_date: '2026-12-12 23:36'
labels:
  - code-review-rust
  - api
dependencies: []
parent_task_id: 'TASK-0364'
modified_files:
  - crates/web/src/status.rs
  - src/config.rs
priority: low
ordinal: 1000
dedup_key: 'API-2:crates/web/src/status.rs:StatusPage'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/web/src/status.rs:53` (`StatusPage`), `crates/web/src/status.rs:85` (`StatusPage::check`); the one caller is `src/config.rs:480`

**What**: `StatusPage` is `#[derive(Deserialize)]` with four `pub` fields. Its invariants (a title that is not blank, no matcher on a reserved label) live in `StatusPage::check`, documented as "the rules serde cannot". Nothing ties deserializing to checking: `AppState::with_status_pages` and `set_status_pages` accept any `Vec<StatusPage>`, checked or not. `Slug`, in the same file, does it the other way (`#[serde(try_from = "String")]`, private field). Slug uniqueness is likewise "expected" by `with_status_pages` and enforced only in the binary's config.

**Why it matters**: API-2: a type that encodes an invariant must enforce it, and a derived `Deserialize` walks around a separate validator. A page with a matcher on a reserved label "would silently match nothing (or everything)", per the doc of `check` itself, so an unchecked page can publish every monitor's name on a public URL. Today the only path is `src/config.rs`, which calls `check`; the next caller (a reload path, a test, an API) has to know to.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 A StatusPage that breaks the rules of check() cannot be built: deserialization goes through a validating step (serde try_from a raw struct, or a deserialize_with), and the fields are private or the constructor is fallible
- [x] #2 A blank title or a reserved-label matcher fails at toml::from_str with the same messages InvalidStatusPage gives today
- [x] #3 src/config.rs no longer needs a separate page.check() call

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0327.06; parent link cleared at triage so the wave can own it.
<!-- SECTION:NOTES:END -->
