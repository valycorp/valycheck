---
id: TASK-0372
title: 'API-2: status page slug uniqueness is enforced only by the binary''s config, not by AppState::with_status_pages or set_status_pages'
status: Done
assignee: []
created_date: '2026-12-12 23:36'
updated_date: '2026-12-13 00:04'
labels:
  - code-review-rust
  - api
dependencies: []
parent_task_id: 'TASK-0376'
modified_files:
  - crates/web/src/lib.rs
  - crates/web/src/status.rs
  - src/config.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/web/src/lib.rs` (`AppState::with_status_pages`, `set_status_pages`), `src/config.rs:476`

**What**: Status page slugs must be unique, but only `FileConfig::validate` in the binary checks it; `with_status_pages` and `set_status_pages` accept any `Vec<StatusPage>` and only document that slugs are "expected" to be unique. With two pages on one slug, `/status/{slug}` serves the first and the entries cache keyed by slug is shared between both.

**Why it matters**: API-2: the invariant lives in one caller. A second caller (a test, a future API) can publish a page whose cache holds another page's monitors.

**Origin**: discovered during TASK-0364 while fixing TASK-0353 (its description names this, its acceptance criteria do not).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 A set of status pages with a repeated slug cannot reach AppState (a validated collection type or a fallible setter)
- [x] #2 src/config.rs relies on that check instead of its own

<!-- AC:END -->
