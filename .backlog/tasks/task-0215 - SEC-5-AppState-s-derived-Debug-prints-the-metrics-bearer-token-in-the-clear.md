---
id: TASK-0215
title: 'SEC-5: AppState''s derived Debug prints the metrics bearer token in the clear'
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
  - crates/web/src/lib.rs
priority: medium
ordinal: 1000
dedup_key: 'SEC-5:crates/web/src/lib.rs:AppState'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/web/src/lib.rs:63 (derive), crates/web/src/lib.rs:91 (field), crates/web/src/lib.rs:198 (with_metrics_token)`

**What**: `AppState` is `#[derive(Clone, Debug)]` and holds `metrics_token: Option<Arc<str>>`, the bearer token that guards `/metrics` and `/metrics/monitors`. Any `{:?}` of the state (a log line, a panic message, an `expect` on a type that embeds it) writes the token verbatim. The binary keeps the same value in a redacting `Secret` (src/config.rs:81, with a test that it stays out of Debug) and unwraps it with `token.expose()` only to hand it to `with_metrics_token(&str)`, where the protection is lost.

**Why it matters**: A secret that is carefully redacted at the config edge becomes printable one call later; a single debug log of the public `AppState` leaks the credential that protects the metrics endpoints on a public bind. SEC-5 asks for the secret to sit in its own newtype whose Debug redacts, so the enclosing struct can keep its derive.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 `metrics_token` is stored in a secret newtype whose `Debug` writes a redaction marker (as `tokens::Plain` and `auth::totp::Secret` already do), so `format!("{:?}", state)` never contains the token
- [x] #2 A test formats an `AppState` built `with_metrics_token("s3cret")` with `{:?}` and asserts the token text is absent
- [x] #3 `metrics::refuse` still compares the token in constant time through an explicit expose accessor

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
AppState.metrics_token is now metrics::Token (redacted Debug, explicit expose()); refuse compares through Token::expose with same_token. Test lib::tests::debug_keeps_the_metrics_token_out.
<!-- SECTION:NOTES:END -->
