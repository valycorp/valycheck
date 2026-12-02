---
id: TASK-0169
title: 'SEC-5: notify Secret (webhook and SMTP passwords) is not zeroized on drop'
status: To Do
assignee: []
created_date: '2026-12-01 22:39'
updated_date: '2026-12-02 19:53'
labels:
  - code-review-rust
  - sec
dependencies: []
parent_task_id: 'TASK-0175'
modified_files:
  - crates/notify/src/secret.rs
  - crates/notify/src/email.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/notify/src/secret.rs:13`

**What**: The new `Secret` newtype (holding `BasicAuth`'s password and `Password::Inline`) redacts `Debug` and exposes its value only through `expose()`, but its `String` is not zeroized on drop, and `Mailer::with_env` copies the password into lettre's `Credentials` as a plain `String`. The crate forbids `unsafe` and has no `zeroize` dependency, so wiping it needs a dependency decision.

**Why it matters**: SEC-5 asks secret types to auto-zeroize on drop; a freed config or a reload leaves webhook and SMTP passwords in freed heap memory until reused.

**Origin**: discovered during TASK-0157 while fixing TASK-0078.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Secret's buffer is wiped on drop (e.g. the zeroize crate), and the SMTP password handed to lettre is held no longer than needed
<!-- AC:END -->
