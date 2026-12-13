---
id: TASK-0367
title: 'SEC-30: a webhook receiver accepts basic_auth over an http:// URL to a remote host, sending the password in clear text'
status: Done
assignee: []
created_date: '2026-12-12 23:30'
updated_date: '2026-12-13 00:09'
labels:
  - code-review-rust
  - security
dependencies: []
parent_task_id: 'TASK-0374'
modified_files:
  - crates/notify/src/receiver.rs
  - crates/notify/src/webhook.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/notify/src/webhook.rs:175` (`WebhookNotifier::notify`), `crates/notify/src/receiver.rs:134` (`WebhookReceiver::basic_auth`)

**What**: A webhook receiver with `basic_auth` and an `http://` URL to a non-loopback host loads fine and sends its password in clear text (base64 in the Authorization header) on every notification. TASK-0346 settled the same case for SMTP by refusing a login over `tls = "none"` unless the host is loopback; the decision recorded there is that webhooks get the same treatment.

**Why it matters**: SEC-30: fail fast at load on a configuration that leaks a credential over the network. The SMTP and webhook paths should agree.

**Origin**: discovered during TASK-0362 while fixing TASK-0346 (its AC #3 records the decision; the implementation sits outside that wave's file scope).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Loading a webhook receiver with basic_auth and an http:// URL to a non-loopback host fails with a message naming both settings, as [smtp] does for tls = "none" with a login
- [x] #2 A test covers http:// with basic_auth to a remote host (refused) and to localhost (accepted)

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
WebhookReceiver now deserializes through a WebhookDef (deny_unknown_fields kept) whose TryFrom refuses basic_auth with an http:// url unless the host is loopback (localhost, 127.0.0.0/8, ::1), reusing email::is_loopback (now pub(crate)). Message: "webhook: `basic_auth` with an `http://` `url` would send the password in clear text to `<host>`; use an `https://` url, or a receiver on localhost". Test: receiver::tests::basic_auth_over_http_is_refused_unless_the_receiver_is_local (remote http refused; localhost/127.x/[::1] accepted; https remote and http without login accepted).
<!-- SECTION:NOTES:END -->
