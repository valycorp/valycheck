---
id: TASK-0177
title: 'SEC-5: lettre Credentials keep the SMTP password unzeroized for the Mailer''s lifetime'
status: Done
assignee: []
created_date: '2026-12-02 20:02'
updated_date: '2026-12-02 20:24'
labels:
  - code-review-rust
  - sec
dependencies: []
parent_task_id: 'TASK-0180'
modified_files:
  - crates/notify/src/email.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/notify/src/email.rs:224`

**What**: `Mailer::with_env` moves the SMTP password into lettre's `Credentials`, a plain `String` pair with derived `Clone` and no zeroize, which the built `AsyncSmtpTransport` keeps for the Mailer's lifetime. `Secret` itself now zeroizes on drop (TASK-0169), so this third-party copy is the last unwiped SMTP password in memory after a reload drops the old Mailer.

**Why it matters**: SEC-5. A reloaded or dropped Mailer leaves the SMTP password in freed heap memory until reused. Fixing it needs either an upstream lettre change (zeroizing Credentials), or building the transport per send from the Secret so the password is held only for one send.

**Origin**: discovered during TASK-0175 while fixing TASK-0169.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 The SMTP password is not kept in an unzeroized buffer beyond what a send needs, or the decision to accept lettre's copy is recorded with its reason

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Took the AC's second option: recorded the decision to accept lettre's unzeroized Credentials copy in plans/PLAN.md (2026-12-02), with a comment at the credentials call in crates/notify/src/email.rs. Building the transport per send would not help: lettre's Mechanism::response formats the password into new unzeroized Strings (then base64) on every AUTH exchange, so per-send building leaves more copies, not fewer.
<!-- SECTION:NOTES:END -->
