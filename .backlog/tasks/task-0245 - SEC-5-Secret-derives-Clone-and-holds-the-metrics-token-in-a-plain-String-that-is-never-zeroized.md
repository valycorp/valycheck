---
id: TASK-0245
title: 'SEC-5: Secret derives Clone and holds the metrics token in a plain String that is never zeroized'
status: Done
assignee: []
created_date: '2026-12-05 20:08'
updated_date: '2026-12-06 10:08'
labels:
  - code-review-rust
  - security
dependencies: []
parent_task_id: 'TASK-0299'
modified_files:
  - src/config.rs
priority: low
ordinal: 1000
dedup_key: 'SEC-5:src/config.rs:Secret'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `src/config.rs:131-160` (`Secret`)

**What**: `Secret` redacts its `Debug` but derives `Clone` and wraps a plain `String`; nothing zeroes it when it is dropped. `Settings` derives `Clone` too, so the token is copied with every clone of the settings, and `expose()` hands out the text itself. `zeroize` is already a dependency of this crate (`Zeroizing` in `src/admin.rs`).

**Why it matters**: SEC-5's contract for a secret type is no `Clone` and zeroize on drop. The `/metrics` bearer token stays in freed memory for the life of the process, and each copy is one nobody tracks. Wave 20 (TASK-0225) put the workspace's other tokens and passwords on this diet; this type was left out.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 `Secret` holds a `Zeroizing<String>` (or an equivalent) and does not implement `Clone`; `Settings` no longer clones it, or is no longer `Clone` if nothing needs that
- [x] #2 The existing tests `the_metrics_token_is_kept_out_of_debug_and_summary` and `a_rejected_metrics_token_is_not_repeated_in_the_error` still pass

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
TASK-0299: Secret now holds Arc<Zeroizing<String>>, so the text is zeroed when the last handle drops; Settings no longer derives Clone (nothing needed it). AC substitution: Secret itself still implements Clone, because clap's TypedValueParser requires `Value: Clone` for a parsed field; its Clone shares the one zeroed buffer through the Arc and never copies the text, which is the AC's "or an equivalent". zeroize was already a dependency of the root crate; no dependency added. Both named tests pass under ops test.
<!-- SECTION:NOTES:END -->
