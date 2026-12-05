---
id: TASK-0198
title: 'SEC-5: Endpoint derives Debug over a Url that carries the check''s password'
status: Done
assignee: []
created_date: '2026-12-04 23:48'
updated_date: '2026-12-05 10:23'
labels:
  - code-review-rust
  - sec
dependencies: []
parent_task_id: 'TASK-0225'
modified_files:
  - crates/checks/src/endpoint.rs
priority: low
ordinal: 1000
dedup_key: 'SEC-5:crates/checks/src/endpoint.rs:Endpoint'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/checks/src/endpoint.rs:29`

**What**: `Endpoint` is `#[derive(Debug)]` and stores the parsed `url: Url` of a Redis, MQTT or WebSocket check. `url::Url`'s own `Debug` prints `username` and `password` fields in clear, so any `{:?}` of an `Endpoint` (or of a type that embeds one) writes the URL's password. Nothing in the crate needs the impl: no production or test code formats an `Endpoint` with `{:?}`, and tests only `unwrap()` the `Result`, which needs `Debug` on `UrlError`, not on `Endpoint`.

**Why it matters**: No reason or log prints it today, so this is latent, but it is the one credential-bearing type in the path that is not redacted: core's check types hand-write `Debug` through `redact_url` precisely so a URL password cannot reach a log or a down reason. A future `{endpoint:?}` in a reason, panic message or trace would leak the broker/Redis password into stored check results and notifications.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 `Endpoint` either has no `Debug` impl or one that never prints the URL's password (destructuring `self`, showing the URL redacted as core's `redact_url` does)
- [x] #2 A test formats an `Endpoint` parsed from a URL with a password with `{:?}` (if a `Debug` impl is kept) and asserts the password is absent

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Removed the derived Debug from Endpoint (nothing used it). AC #2 applies only if a Debug impl is kept; with none, the substitute check is that the workspace builds without Endpoint: Debug (ops verify / ops test pass), so no {:?} of an Endpoint can compile.
<!-- SECTION:NOTES:END -->
