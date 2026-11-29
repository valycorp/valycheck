---
id: TASK-0038
title: 'notify: Email receiver (lettre SMTP)'
status: Done
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-29 13:03'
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
- [x] #1 Mock SMTP server test asserts recipients, subject and body
- [x] #2 Connection errors surface in send history

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
From TASK-0035: EmailReceiver currently has only `to` (deny_unknown_fields); SMTP server/auth settings and password_env still need a home (a global [smtp] table or fields on the receiver).

From TASK-0037: EmailReceiver::render(&Context::new(&notification, base_url)) returns EmailMessage { subject, body } (plain text, defaults DEFAULT_EMAIL_SUBJECT/DEFAULT_EMAIL_BODY or the receiver's `subject`/`body` templates). An HTML part would need its own template field.

Done (feat/receiver-email). SMTP settings live in a global [smtp] table (valycheck_notify::Smtp, Deserialize): host, port (default by tls: 587/465/25), tls = starttls|tls|none (STARTTLS required, not opportunistic), from (Mailbox), optional username + password or password_env. EmailReceiver gained an `html` template (DEFAULT_EMAIL_HTML, HTML-escaped); EmailMessage has `html`. Mailer::new(&Smtp) reads password_env once (missing var = error at startup); EmailNotifier::new(mailer, &alerting, base_url) implements Notifier for the email receivers only. Tests: fake tokio SMTP server asserts AUTH, MAIL/RCPT envelope, subject, text and HTML parts; refused connection and 550 recipient are Err; a dispatcher run against a closed port records the connection error in the send log. The [smtp] table is not parsed by the binary yet: see the note on TASK-0027.

<!-- SECTION:NOTES:END -->
