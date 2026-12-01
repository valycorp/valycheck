---
id: TASK-0148
title: 'ARCH-9: The views module tree is public although nothing outside the crate uses it'
status: Done
assignee: []
created_date: '2026-12-01 19:50'
updated_date: '2026-12-01 22:32'
labels:
  - code-review-rust
  - structure
dependencies: []
parent_task_id: 'TASK-0162'
modified_files:
  - crates/web/src/lib.rs
  - crates/web/src/views/mod.rs
priority: low
ordinal: 1000
dedup_key: 'ARCH-9:crates/web/src/lib.rs:views'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/web/src/lib.rs:23` (`pub mod views;`), `crates/web/src/views/mod.rs:5-13` (`pub mod auth`, `badge`, `charts`, `layout`, `monitors`, `status`), `:19` (`pub use layout::{Flash, FlashKind, page}`), `:26`, `:40`

**What**: `valycheck_web::views` and six of its submodules are `pub`, exporting page renderers, row and chart types and formatting helpers. The binary imports only root items (`AppState`, `AuthConfig`, `Metrics`, the control traits, `StatusPage`, `serve`, `check_credentials`, `hash_password`); nothing references `valycheck_web::views`. The other six view modules are already `pub(crate)`.

**Why it matters**: Every `pub` view function is API the crate must keep stable and document, dead-code analysis cannot see unused renderers behind a `pub` path, and the mix of `pub` and `pub(crate)` siblings has no visible rule.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 `views` and all its submodules are `pub(crate)` (or private), and the crate builds with no new `unreachable_pub`/dead-code warnings left unaddressed
- [x] #2 The crate-level docs describe the public surface as the root re-exports only

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.06; parent link cleared at triage so the finding can join a wave.
<!-- SECTION:NOTES:END -->
