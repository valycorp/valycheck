---
id: TASK-0117
title: 'SEC-5: StoredTotp keeps the raw TOTP key in a public, clonable Vec<u8> with no zeroize, and its Debug reaches through self'
status: Done
assignee: []
created_date: '2026-12-01 19:50'
updated_date: '2026-12-01 22:33'
labels:
  - code-review-rust
  - security
dependencies: []
parent_task_id: 'TASK-0159'
modified_files:
  - crates/store/src/totp.rs
priority: medium
ordinal: 1000
dedup_key: 'SEC-5:crates/store/src/totp.rs:StoredTotp'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/store/src/totp.rs:8-24`

**What**: `StoredTotp` holds the admin's shared TOTP key, a raw secret that cannot be hashed. It derives `Clone`, exposes it as `pub secret: Vec<u8>`, and nothing wipes the buffer on drop. Its hand-written `Debug` (line 17) builds the output from `self.last_step` rather than destructuring `self`, so a field added later is silently left out or, if someone adds it by habit, printed.

**Why it matters**: Every `Store::totp()` call hands out a fresh heap copy of the key that lingers after drop and can be cloned freely; SEC-5 asks for a secret newtype with redacted `Debug`, no casual `Clone`, and zeroize on drop. The redaction itself is in place and tested; the gap is the type's handling of the key bytes and the non-exhaustive `Debug`.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 The key lives in a dedicated secret type (private field, redacting `Debug`, zeroized on drop) and `StoredTotp` can go back to a derived `Debug`, or its hand-written `Debug` destructures `self`
- [x] #2 `Clone` on the secret is removed or made explicit at the call sites that need it
- [x] #3 The existing `debug_hides_the_secret` test still passes

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.05; parent link cleared at triage so the finding can join a wave.

New public TotpKey(Zeroizing<Vec<u8>>): private field, Debug writes [redacted], no Clone, expose() for reads; StoredTotp now derives Debug and drops Clone/PartialEq/Eq. The web crate copies explicitly with expose().to_vec() where totp-rs needs owned bytes.

<!-- SECTION:NOTES:END -->
