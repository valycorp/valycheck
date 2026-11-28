---
id: TASK-0038
title: 'notify: Email receiver (lettre SMTP)'
status: To Do
assignee: []
created_date: '2026-11-28 20:48'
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
