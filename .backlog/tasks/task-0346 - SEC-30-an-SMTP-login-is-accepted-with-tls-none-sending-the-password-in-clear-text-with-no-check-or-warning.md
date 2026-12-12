---
id: TASK-0346
title: 'SEC-30: an SMTP login is accepted with tls = "none", sending the password in clear text with no check or warning'
status: To Do
assignee: []
created_date: '2026-12-12 17:28'
updated_date: '2026-12-12 17:47'
labels:
  - code-review-rust
  - security
dependencies: []
parent_task_id: 'TASK-0362'
modified_files:
  - crates/notify/src/email.rs
priority: medium
ordinal: 1000
dedup_key: 'SEC-30:crates/notify/src/email.rs:TryFrom<SmtpDef> for Smtp'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/notify/src/email.rs:116` (`TryFrom<SmtpDef> for Smtp`), `crates/notify/src/email.rs:216`, `crates/notify/src/email.rs:231` (`Mailer::with_env`)

**What**: `TryFrom<SmtpDef>` validates host, sender and the username/password pairing, but accepts `tls = "none"` together with `username` and `password`/`password_env`. `Mailer::with_env` then builds `AsyncSmtpTransport::builder_dangerous(host).tls(Tls::None)` and attaches the credentials, so every send performs SMTP AUTH over an unencrypted connection to whatever host is configured. Nothing rejects the combination, limits it to a loopback host, or logs a warning.

**Why it matters**: `SmtpTls::None` is documented as "for a trusted local relay", which normally needs no login; with a login and a remote host the SMTP password crosses the network readable by anyone on the path. SEC-30 asks configuration to be validated at startup and to fail fast on insecure settings. Related candidate, not filed separately: a webhook receiver with `basic_auth` and an `http://` URL (`crates/notify/src/webhook.rs`, `WebhookNotifier::notify`) sends its password the same way.

<!-- scan confidence: candidates to inspect -->
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Loading an `[smtp]` table with `tls = "none"` and a login either fails with a message naming both settings or requires an explicit opt-in, or at minimum logs a warning once at startup
- [ ] #2 A test covers the `tls = "none"` plus login combination
- [ ] #3 The decision for `basic_auth` over an `http://` webhook URL is recorded (same treatment or documented exception)
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0327.04; parent link cleared at triage so the wave can own it.
<!-- SECTION:NOTES:END -->
