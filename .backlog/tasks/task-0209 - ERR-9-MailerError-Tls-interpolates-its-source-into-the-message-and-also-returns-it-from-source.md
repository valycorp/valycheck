---
id: TASK-0209
title: 'ERR-9: MailerError::Tls interpolates its source into the message and also returns it from source()'
status: Done
assignee: []
created_date: '2026-12-04 23:48'
updated_date: '2026-12-05 10:25'
labels:
  - code-review-rust
  - err
dependencies: []
parent_task_id: 'TASK-0226'
modified_files:
  - crates/notify/src/email.rs
priority: low
ordinal: 1000
dedup_key: 'ERR-9:crates/notify/src/email.rs:MailerError'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/notify/src/email.rs:165, crates/notify/src/email.rs:174`

**What**: `Display for MailerError` renders `Tls(e)` as `smtp: TLS setup: {e}` (email.rs:165) while `Error::source` returns the same `e` (email.rs:174).

**Why it matters**: A chain-walking printer reports the lettre TLS error twice (`smtp: TLS setup: X: X`). `Mailer::new` errors are printed at startup and on reload, which is where an operator reads them.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 `MailerError::Tls` yields its cause once in a walked chain: the message is `smtp: TLS setup` with the lettre error as `source()`, or the message keeps the cause and `source()` returns `None`
- [x] #2 A test asserts the lettre error text appears exactly once when the chain of a `MailerError::Tls` is printed

<!-- AC:END -->
