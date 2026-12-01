---
id: TASK-0078
title: 'SEC-5: BasicAuth redacts its password with a field-access Debug and keeps it as a public plain String'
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
  - crates/notify/src/webhook.rs
  - crates/notify/src/email.rs
priority: low
ordinal: 1000
dedup_key: 'SEC-5:crates/notify/src/webhook.rs:BasicAuth'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/notify/src/webhook.rs:55-71`; related `crates/notify/src/email.rs:74-90` (`Password`)

**What**: `BasicAuth`'s hand-written `Debug` reaches through `self.username` and writes a literal for the password instead of destructuring `self`. The password is `pub password: String` on a `Clone` type; `Password::Inline(String)` is the same shape. Neither is a secret newtype and neither is zeroized on drop.

**Why it matters**: SEC-5. The field-access `Debug` keeps compiling when a field is added, so a future secret field (token, bearer) is silently either printed or omitted; the destructuring form (`let Self { username, password: _ } = self;`) fails to compile instead. A public `String` field lets any dependant format or log the password directly, and the enclosing `WebhookReceiver`/`Receiver`/`Alerting` all derive `Debug` and rely on this one impl.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 `BasicAuth`'s `Debug` destructures `self` exhaustively
- [x] #2 The password is held in a private secret newtype whose `Debug` is redacted (shared by `BasicAuth` and `Password::Inline`), exposed only through an explicit accessor
- [x] #3 A test asserts `format!("{:?}")` of a `WebhookReceiver` with basic auth and of an `Smtp` with an inline password contains neither secret

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.04; parent link cleared at triage so the finding can join a wave.

Wave TASK-0157: New Secret newtype (redacted Debug, expose()) shared by BasicAuth.password and Password::Inline; BasicAuth fields private with accessors, Debug destructures self. Zeroize on drop not in the ACs; filed as TASK-0169.

<!-- SECTION:NOTES:END -->
