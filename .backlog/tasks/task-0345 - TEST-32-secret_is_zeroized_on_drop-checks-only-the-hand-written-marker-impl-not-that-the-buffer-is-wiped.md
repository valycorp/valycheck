---
id: TASK-0345
title: 'TEST-32: secret_is_zeroized_on_drop checks only the hand-written marker impl, not that the buffer is wiped'
status: Done
assignee: []
created_date: '2026-12-12 17:28'
updated_date: '2026-12-12 23:30'
labels:
  - code-review-rust
  - test-quality
dependencies: []
parent_task_id: 'TASK-0362'
modified_files:
  - crates/notify/src/secret.rs
priority: low
ordinal: 1000
dedup_key: 'TEST-32:crates/notify/src/secret.rs:tests::secret_is_zeroized_on_drop'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/notify/src/secret.rs:57`

**What**: The test body is `fn zeroizes_on_drop<T: ZeroizeOnDrop>() {}` plus `zeroizes_on_drop::<Secret>()`. `ZeroizeOnDrop` is a marker trait that this file implements by hand with an empty body (`impl ZeroizeOnDrop for Secret {}`, line 38), so the test passes by construction: it would still pass if the `Drop` impl at line 32 were deleted or stopped calling `self.0.zeroize()`.

**Why it matters**: The name promises the behaviour the type exists for (no password left in freed memory) while verifying only that a marker line is present. TEST-32: an assertion that restates what the source declares cannot fail for a reason anyone cares about.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 The test fails when `Drop for Secret` no longer wipes the string (for example by deriving `ZeroizeOnDrop` so the marker and the wipe cannot drift apart, or by observing the buffer through a test seam), or it is renamed to say it checks only the marker
- [x] #2 No tautological marker-only check is left under a name that claims the wipe is tested

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0327.04; parent link cleared at triage so the wave can own it.

Secret now derives Zeroize and ZeroizeOnDrop (zeroize `derive` feature); the hand-written Drop and empty marker impl are gone, so the marker and the wipe cannot drift. secret_is_zeroized_on_drop replaced by zeroize_wipes_the_secret, which asserts the derived Zeroize empties the string.

<!-- SECTION:NOTES:END -->
