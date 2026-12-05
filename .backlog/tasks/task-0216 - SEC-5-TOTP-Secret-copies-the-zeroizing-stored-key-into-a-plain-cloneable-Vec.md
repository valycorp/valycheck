---
id: TASK-0216
title: 'SEC-5: TOTP Secret copies the zeroizing stored key into a plain cloneable Vec'
status: Done
assignee: []
created_date: '2026-12-04 23:48'
updated_date: '2026-12-05 10:23'
labels:
  - code-review-rust
  - sec
dependencies: []
parent_task_id: 'TASK-0225'
modified_files:
  - crates/web/src/auth/totp.rs
  - crates/web/src/auth/second_factor.rs
priority: medium
ordinal: 1000
dedup_key: 'SEC-5:crates/web/src/auth/totp.rs:Secret'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/web/src/auth/totp.rs:32-33 (derive Clone, Vec<u8> with no zeroize), crates/web/src/auth/second_factor.rs:97 (Secret::from_bytes(totp.secret.expose().to_vec()))`

**What**: `auth::totp::Secret` is `#[derive(Clone, PartialEq, Eq)] struct Secret(Vec<u8>)`: it redacts `Debug` but is freely cloneable and is not wiped on drop. The store hands the TOTP key out as `TotpKey(Zeroizing<Vec<u8>>)` (crates/store/src/totp.rs:48), and `second_factor::check` immediately copies it with `totp.secret.expose().to_vec()` into this non-zeroizing type on every code check, so each login leaves an unwiped copy of the shared key on the heap. `Clone` is used only by a test (totp.rs:214).

**Why it matters**: SEC-5 requires secret types to disable Clone and zeroize on drop. The store already pays for that guarantee; the web crate silently discards it for the one long-lived authentication secret it handles, widening its exposure in freed heap memory and core dumps.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 `Secret` holds its bytes in `Zeroizing<Vec<u8>>` (or borrows the store's `TotpKey` bytes instead of copying them), so the key is wiped when the value drops
- [x] #2 `Secret` no longer derives `Clone`; the test that clones it compares another way
- [x] #3 `matching_step`/`code` behaviour and the existing TOTP tests are unchanged

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Secret now wraps Zeroizing<Vec<u8>> (zeroize added to the web crate) and no longer derives Clone; the round-trip test compares as_bytes(). TOTP tests unchanged and passing.
<!-- SECTION:NOTES:END -->
