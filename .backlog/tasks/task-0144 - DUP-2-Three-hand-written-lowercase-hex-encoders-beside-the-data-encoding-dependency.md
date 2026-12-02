---
id: TASK-0144
title: 'DUP-2: Three hand-written lowercase-hex encoders beside the data-encoding dependency'
status: Done
assignee: []
created_date: '2026-12-01 19:50'
updated_date: '2026-12-01 22:32'
labels:
  - code-review-rust
  - duplication
dependencies: []
parent_task_id: 'TASK-0162'
modified_files:
  - crates/web/src/assets.rs
  - crates/web/src/tokens.rs
  - crates/web/src/manage.rs
priority: low
ordinal: 1000
dedup_key: 'DUP-2:crates/web/src/assets.rs:hex'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/web/src/assets.rs:73-80` (`hex`), `crates/web/src/tokens.rs:63-70` (`hex`), `crates/web/src/manage.rs:99-107` (`random_hex`, the same loop inline)

**What**: The same `String::with_capacity` + `write!(out, "{byte:02x}")` loop is written three times. The crate already depends on `data-encoding` and uses `HEXLOWER.encode` for the same job in `crates/web/src/auth/totp.rs:168`.

**Why it matters**: Two of the three produce credentials (API tokens, push tokens and monitor ids); one implementation is easier to keep right than three.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 All three sites call `data_encoding::HEXLOWER.encode` (or one shared helper), and the hand-written loops are removed
- [x] #2 Existing token-format tests (`vct_` + 64 hex digits, 64-digit push tokens) still pass

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.06; parent link cleared at triage so the finding can join a wave.
<!-- SECTION:NOTES:END -->
