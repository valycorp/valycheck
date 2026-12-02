---
id: TASK-0104
title: 'SEC-7: PushCheck::accepts hand-rolls a constant-time compare on black_box'
status: Done
assignee: []
created_date: '2026-12-01 19:50'
updated_date: '2026-12-01 22:25'
labels:
  - code-review-rust
  - security
dependencies: []
parent_task_id: 'TASK-0158'
modified_files:
  - crates/core/src/check.rs
  - crates/core/Cargo.toml
  - Cargo.toml
priority: low
ordinal: 1000
dedup_key: 'SEC-7:crates/core/src/check.rs:PushCheck::accepts'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/core/src/check.rs:277-284`

**What**: The push-token comparison is a hand-written XOR fold whose result is passed through `std::hint::black_box` to keep the optimizer from short-circuiting it. The standard library documents `black_box` as best-effort only and explicitly says it must not be relied on for cryptographic or security purposes; nothing stops LLVM from vectorising or early-exiting the fold itself, and the doc comment promises a timing property the code cannot guarantee.

**Why it matters**: SEC-7 asks for `subtle::ConstantTimeEq` for comparisons of sensitive data. Practical risk is low (UI-generated tokens are 256 random bits and the attack is over the network; the scheduler also iterates every push monitor per request), which is why this is Low, but file-configured tokens are operator-chosen and may be short.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 `PushCheck::accepts` compares with `subtle::ConstantTimeEq` (declared in `[workspace.dependencies]`) or an equivalent audited primitive, with no `black_box`
- [x] #2 The doc comment states only the guarantee the implementation provides
- [x] #3 Existing `accepts_only_the_exact_token` cases still pass

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.03; parent link cleared at triage so the finding can join a wave.

Fixed in wave TASK-0158: PushCheck::accepts uses subtle::ConstantTimeEq (subtle 2.6.1 in [workspace.dependencies], already in Cargo.lock); doc states only what subtle provides; accepts_only_the_exact_token passes.

<!-- SECTION:NOTES:END -->
