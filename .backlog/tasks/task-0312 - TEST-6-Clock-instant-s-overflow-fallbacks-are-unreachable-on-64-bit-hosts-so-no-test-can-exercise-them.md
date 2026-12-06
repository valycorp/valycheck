---
id: TASK-0312
title: 'TEST-6: Clock::instant''s overflow fallbacks are unreachable on 64-bit hosts, so no test can exercise them'
status: Done
assignee: []
created_date: '2026-12-06 08:53'
updated_date: '2026-12-06 15:18'
labels:
  - code-review-rust
  - test
dependencies: []
parent_task_id: 'TASK-0322'
modified_files:
  - crates/notify/src/dispatch.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/notify/src/dispatch.rs:241-247` (`Clock::instant`)

**What**: TASK-0255's description names these fallbacks alongside the dispatcher's store-failure branches, but its acceptance criteria cover only the store methods and `Wake::Input(None)`. `Clock::instant` falls back to a year ahead when `Instant::checked_add` overflows, and to now when even that does. With `at` at most `Timestamp::MAX` and a 64-bit `Instant`, the first `checked_add` never overflows, so both later arms are dead on every host the suite runs on (macOS, Linux x86_64 and aarch64). The first `unwrap_or_default`, which handles a time in the past, is exercised by the restored-alert tests.

**Why it matters**: TEST-6 (test error paths and edge cases). Either the two arms are unreachable and can go, or the deadline computation needs something injectable to be testable. TASK-0255 closes without them, so this is where the thread lives.

**Origin**: discovered during TASK-0304 while fixing TASK-0255; not fixed there because no test on a 64-bit host can reach the arms.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Clock::instant's two overflow fallbacks are either removed as unreachable or covered by a test that reaches them on the hosts ops test runs on

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Covered rather than removed: the deadline arithmetic moved into a free fn deadline(now, ahead) in crates/notify/src/dispatch.rs, which Clock::instant calls with Instant::now(). Tests in dispatch/tests.rs find the latest instant the platform holds (binary search over checked_add) and reach both fallbacks: three years ahead of a point two years short of it gives a year ahead, and anything ahead of the edge gives the edge itself.
<!-- SECTION:NOTES:END -->
