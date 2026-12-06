---
id: TASK-0261
title: 'TEST-5: Windows::iter, Windows::is_empty, IntoIterator for &Windows, Stopped''s Display and the effect of Alert::with_annotation have no test'
status: Done
assignee: []
created_date: '2026-12-05 20:09'
updated_date: '2026-12-06 08:54'
labels:
  - code-review-rust
  - test
dependencies: []
parent_task_id: 'TASK-0304'
modified_files:
  - crates/notify/src/maintenance.rs
  - crates/notify/src/dispatch/tests.rs
  - crates/notify/src/alert.rs
priority: low
ordinal: 1000
dedup_key: 'TEST-5:crates/notify/src/maintenance.rs:Windows'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/notify/src/maintenance.rs:303-312` (`Windows::iter`, `Windows::is_empty`), `:321-328` (`IntoIterator for &'a Windows`), `crates/notify/src/dispatch.rs:250-260` (`Stopped`), `crates/notify/src/alert.rs:186-191` (`Alert::with_annotation`)

**What**: five public items have no test that checks what they do.

- `Windows::iter` and `IntoIterator for &Windows`: nothing in the crate iterates a `Windows`; the root uses both (`src/maintenance.rs:143`, `src/scheduler.rs:115`).
- `Windows::is_empty`: never called in a test.
- `Stopped`: tests only unwrap `Ok` from the handle; the `Display` text and the `Error` impl that the web and the scheduler show are never produced.
- `Alert::with_annotation`: its only use (`alert.rs:312`) checks that the fingerprint does not change; that the annotation is stored, and replaces one of the same name, is never asserted.

**Why it matters**: TEST-5 (every public API function has at least one test). These are small, but they are the crate's public surface: the root crate calls them across the crate boundary, where a change in behaviour is not caught by a test in this crate. `for w in &windows` delegating to `iter()`, for example, can be broken by an edit to either impl without a failing test here.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 A maintenance test iterates a Windows with two windows through iter() and through &windows and gets both, in order, and asserts is_empty on an empty and a non-empty Windows
- [x] #2 A dispatcher test stops the dispatcher (drops or cancels its run), calls the handle, and asserts the Err's Display text
- [x] #3 An alert test asserts that with_annotation adds the annotation and replaces an existing one under the same name

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Fixed in TASK-0304: maintenance tests iterate a two-window Windows through iter() and a &Windows and assert is_empty; a dispatcher test stops the dispatcher and asserts the handle's Err(Stopped) and its Display text; an alert test asserts with_annotation adds and replaces.
<!-- SECTION:NOTES:END -->
