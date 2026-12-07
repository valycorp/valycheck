---
id: TASK-0318
title: 'SEC-5: the web crate''s metrics::Token copies the metrics token into an Arc<str> that is never zeroized'
status: Done
assignee: []
created_date: '2026-12-06 10:08'
updated_date: '2026-12-06 15:14'
labels:
  - code-review-rust
  - security
dependencies: []
parent_task_id: 'TASK-0323'
modified_files:
  - crates/web/src/metrics.rs
  - crates/web/src/lib.rs
  - src/app.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/web/src/metrics.rs:323` (`Token(Arc<str>)`), `crates/web/src/lib.rs:243` (`with_metrics_token(&str)`), `src/app.rs:260-261`

**What**: TASK-0245 made the binary's `config::Secret` hold the `/metrics` bearer token in an `Arc<Zeroizing<String>>`, zeroed on drop. `src/app.rs` then hands `token.expose()` to `AppState::with_metrics_token(&str)`, which copies it into `metrics::Token(Arc<str>)`. That copy lives for the whole process and is never zeroed, so the zeroizing in config covers one copy of two.

**Why it matters**: SEC-5's contract for a secret is zeroize on drop. The web state's copy is the long-lived one, so the token still sits in freed memory after shutdown or a state rebuild, the case TASK-0245 set out to close.

**Origin**: discovered during TASK-0299 while fixing TASK-0245.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 metrics::Token holds its text in a zeroizing buffer (for example Arc<Zeroizing<String>>, or takes the config Secret's shared buffer), so no copy of the metrics token outlives its last handle unzeroed
- [x] #2 The metrics token tests in crates/web/src/metrics/tests.rs still pass

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Fixed in TASK-0323: `metrics::Token` now holds `Arc<Zeroizing<String>>` (crates/web/src/metrics.rs); `Token::new(&str)` copies the text straight into the zeroizing buffer, so the web state's long-lived copy is zeroed when its last handle drops. `with_metrics_token(&str)` and src/app.rs are unchanged (the config Secret's buffer is borrowed only for the copy). zeroize was already a dependency of crates/web. metrics token tests pass under `ops test`.
<!-- SECTION:NOTES:END -->
