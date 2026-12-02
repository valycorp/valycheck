---
id: TASK-0080
title: 'SEC-21: HttpUrl derives Debug and prints receiver URLs that http.rs treats as secret-bearing'
status: Done
assignee: []
created_date: '2026-12-01 19:49'
updated_date: '2026-12-01 22:39'
labels:
  - code-review-rust
  - sec
dependencies: []
parent_task_id: 'TASK-0157'
modified_files:
  - crates/notify/src/receiver.rs
priority: low
ordinal: 1000
dedup_key: 'SEC-21:crates/notify/src/receiver.rs:HttpUrl'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/notify/src/receiver.rs:91-93`; contrast `crates/notify/src/http.rs:128-134`

**What**: `http::describe` strips the URL from reqwest errors with the comment "The URL is left out, as it may hold a secret" (webhook URLs commonly carry a token in the path or query, and `HttpUrl` accepts `user:pass@host`). But `HttpUrl` derives `Debug`, and so do `WebhookReceiver`, `AlertmanagerReceiver`, `Receiver`, `NamedReceiver` and `Alerting`, so any `{:?}` of the alerting config prints the full URL. `Headers` and `BasicAuth` in the same struct are redacted; the URL is the one secret-bearing field that is not.

**Why it matters**: SEC-21. No current call site logs the config with `{:?}` (dormant), but the type invites it: a debug log, a panic message or an `assert_eq!` failure on `Alerting` would leak webhook tokens. The crate already decided URLs are sensitive; `Debug` should agree.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 `HttpUrl`'s `Debug` prints at most scheme and host (no userinfo, path or query)
- [x] #2 A test asserts `format!("{:?}")` of a `WebhookReceiver` whose URL has a token in the path and userinfo does not contain them

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.04; parent link cleared at triage so the finding can join a wave.

Wave TASK-0157: HttpUrl Debug prints scheme://host[:port] only; parsing now also requires a non-empty host after any userinfo. Test in receiver.rs.

<!-- SECTION:NOTES:END -->
