---
id: TASK-0038
title: 'notify: Email receiver (lettre SMTP)'
status: To Do
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-29 12:24'
labels:
  - phase-3
  - notify
  - receiver
dependencies:
  - TASK-0035
  - TASK-0037
parent_task_id: 'TASK-0004'
modified_files:
  - crates/notify/src/email.rs
priority: high
ordinal: 1000
dedup_key: 'plan-p3-email'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
lettre async SMTP with STARTTLS/TLS/none, auth from config or env (no secrets in TOML required: support `password_env`). Multipart text + HTML.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Mock SMTP server test asserts recipients, subject and body
- [ ] #2 Connection errors surface in send history
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
From TASK-0035: EmailReceiver currently has only `to` (deny_unknown_fields); SMTP server/auth settings and password_env still need a home (a global [smtp] table or fields on the receiver).

From TASK-0037: EmailReceiver::render(&Context::new(&notification, base_url)) returns EmailMessage { subject, body } (plain text, defaults DEFAULT_EMAIL_SUBJECT/DEFAULT_EMAIL_BODY or the receiver's `subject`/`body` templates). An HTML part would need its own template field.

<!-- SECTION:NOTES:END -->
