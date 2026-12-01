---
id: TASK-0072
title: 'ERR-10: Public API of valycheck-notify returns Result<_, String> throughout'
status: Done
assignee: []
created_date: '2026-12-01 19:49'
updated_date: '2026-12-01 22:39'
labels:
  - code-review-rust
  - err
dependencies: []
parent_task_id: 'TASK-0157'
modified_files:
  - crates/notify/src/dispatch.rs
  - crates/notify/src/email.rs
  - crates/notify/src/lib.rs
  - crates/notify/src/route.rs
  - crates/notify/src/template.rs
  - crates/notify/src/maintenance.rs
  - crates/notify/src/http.rs
  - crates/notify/src/webhook.rs
  - crates/notify/src/alertmanager.rs
priority: medium
ordinal: 1000
dedup_key: 'ERR-10:crates/notify/src/dispatch.rs:Notifier::notify'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/notify/src/dispatch.rs:58` (and the list below)

**What**: Every fallible public function in the crate reports its error as a bare `String`. Candidates (production code only):
- `crates/notify/src/dispatch.rs:58` `Notifier::notify -> Result<(), String>` (trait; implemented at `webhook.rs:101`, `alertmanager.rs:97`, `email.rs:245`)
- `crates/notify/src/lib.rs:69` `Alerting::new`
- `crates/notify/src/route.rs:258` `RouteTree::new`
- `crates/notify/src/email.rs:167` `Mailer::new`, `email.rs:205` `Mailer::send`
- `crates/notify/src/template.rs:85` `Template::render`, `template.rs:144` `EmailReceiver::render`, `template.rs:160` `WebhookReceiver::render`
- `crates/notify/src/maintenance.rs:69` `Window::once`, `:92` `Window::from_stored`, `:143` `Schedule::once`, `:189` `Recurrence::new`
- `crates/notify/src/http.rs:84` `http::post` (crate-private; it already has a private `Failure { message, transient }` and flattens it to a String on the way out)

The `TryFrom<...> for X { type Error = String }` impls that exist only to feed `#[serde(try_from)]` are a lesser concern and can keep a Display-only error.

**Why it matters**: ERR-10 / ERR-2. Callers cannot tell a template error from a transport error from a rejected recipient, or a transient failure from a permanent one, without parsing text. The dispatcher stores the string in the send log and retries every failure the same way after `group_interval`; the binary (`src/app/alerting.rs`) propagates `String` further. The transient/permanent distinction `http.rs` already computes is discarded at the crate boundary.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 The send path (`Notifier::notify`, `Mailer::send`, `http::post`, template rendering) returns a domain error enum implementing `std::error::Error`, with variants for at least render, transport/timeout, and rejected-by-receiver failures
- [x] #2 Config validation (`Alerting::new`, `RouteTree::new`, `Window`/`Schedule`/`Recurrence` constructors, `Mailer::new`) returns a typed error instead of `String`
- [x] #3 The send log still records a human-readable message (the error Display), and existing tests asserting on messages pass or are updated

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.04; parent link cleared at triage so the finding can join a wave.

Wave TASK-0157: Typed errors: SendError (Render, UnknownReceiver, Setup, Transport, Timeout, Rejected{transient}) on Notifier::notify, Mailer::send, http::post and webhook rendering; TemplateError for rendering; AlertingError for Alerting::new/RouteTree::new; WindowError for Window/Schedule/Recurrence; MailerError for Mailer::new. The send log stores the Display text. serde-only TryFrom impls keep String; Matcher::from_str filed as TASK-0170.

<!-- SECTION:NOTES:END -->
