---
id: TASK-0113
title: 'VER-8: PingCheck uses the NonZeroU8 alias instead of NonZero<u8>'
status: Done
assignee: []
created_date: '2026-12-01 19:50'
updated_date: '2026-12-01 22:25'
labels:
  - code-review-rust
  - idioms
dependencies: []
parent_task_id: 'TASK-0158'
modified_files:
  - crates/core/src/check.rs
priority: low
ordinal: 1000
dedup_key: 'VER-8:crates/core/src/check.rs:PingCheck'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/core/src/check.rs:2` (import), `:250` (`pub count: NonZeroU8`), `:253-254` (`default_ping_count`)

**What**: `PingCheck::count` and its default use the per-width alias `std::num::NonZeroU8`. The workspace MSRV is 1.100, far past 1.79 where the generic `NonZero<T>` stabilised.

**Why it matters**: VER-8: `NonZero<u8>` is the preferred spelling in new code; the alias is the same type, so this is a spelling-only change with no API impact.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 `PingCheck::count` and `default_ping_count` are spelled `NonZero<u8>`, importing `std::num::NonZero`; users in other crates still compile

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.03; parent link cleared at triage so the finding can join a wave.

Fixed in wave TASK-0158: PingCheck.count and default_ping_count use NonZero<u8>; other crates still compile.

<!-- SECTION:NOTES:END -->
