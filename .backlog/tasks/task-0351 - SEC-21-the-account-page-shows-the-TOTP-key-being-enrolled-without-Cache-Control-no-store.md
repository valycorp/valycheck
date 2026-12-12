---
id: TASK-0351
title: 'SEC-21: the account page shows the TOTP key being enrolled without Cache-Control: no-store'
status: To Do
assignee: []
created_date: '2026-12-12 17:31'
updated_date: '2026-12-12 17:47'
labels:
  - code-review-rust
  - security
dependencies: []
parent_task_id: 'TASK-0364'
modified_files:
  - crates/web/src/auth/second_factor.rs
priority: medium
ordinal: 1000
dedup_key: 'SEC-21:crates/web/src/auth/second_factor.rs:account_page'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/web/src/auth/second_factor.rs:197` (`account_page`), also `:205` (`refused`) and `:271` (`verified_totp`), which answer with the same `account()` markup

**What**: While a key is being enrolled, `account()` renders `TotpView::Enrolling`: the base32 TOTP key, the full `otpauth://` URI and its QR code (`views/account.rs:64`). `account_page` answers it as plain markup, and so does `refused` (the 422 after a wrong confirmation code). Neither goes through `views::no_store`. The recovery-codes page (`confirm`, `regenerate`) and the new API token page do, with the stated reason "the browser keeps no copy of it in its history or its back-forward cache" (`views/layout.rs:121`).

**Why it matters**: The TOTP key is the longer-lived credential of the two: recovery codes are single-use, the key generates every future code. A copy of the enrolment page left in the browser's cache or back-forward cache on a shared machine gives the second factor away once the admin confirms it. SEC-21 is the nearest rule (no secrets in output that outlives its purpose); the crate already has the helper and the policy, this page is just outside it.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Every response that renders TotpView::Enrolling carries Cache-Control: no-store (GET /account and the 422 from POST /account/totp/confirm)
- [ ] #2 A test asserts the header on GET /account while a key is being enrolled
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0327.06; parent link cleared at triage so the wave can own it.
<!-- SECTION:NOTES:END -->
