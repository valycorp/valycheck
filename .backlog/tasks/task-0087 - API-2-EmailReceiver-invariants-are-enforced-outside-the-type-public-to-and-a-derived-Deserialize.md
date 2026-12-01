---
id: TASK-0087
title: 'API-2: EmailReceiver invariants are enforced outside the type: public `to` and a derived Deserialize'
status: Done
assignee: []
created_date: '2026-12-01 19:49'
updated_date: '2026-12-01 22:39'
labels:
  - code-review-rust
  - api
dependencies: []
parent_task_id: 'TASK-0157'
modified_files:
  - crates/notify/src/receiver.rs
  - crates/notify/src/email.rs
  - crates/notify/src/route.rs
priority: low
ordinal: 1000
dedup_key: 'API-2:crates/notify/src/receiver.rs:EmailReceiver'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/notify/src/receiver.rs:31-49`; checks at `receiver.rs:146-153`; re-check at `crates/notify/src/email.rs:207-212`

**What**: `EmailReceiver::to` is documented as "at least one, each an address with an `@`", but the field is `pub`, the type derives `Deserialize` with no `try_from`, and the checks live in `TryFrom<ReceiverDef> for NamedReceiver`. An `EmailReceiver` deserialized or built directly skips them. `Mailer::send` therefore parses every address again and has an "is not an email address" error path for a state the config is supposed to have ruled out. The same shape, to a lesser degree: `Matcher` (`crates/notify/src/route.rs:48-57`) validates its label name in `FromStr` but exposes `name`/`op`/`value` as public fields, and `NamedReceiver` exposes `name` (validated non-blank) as a public field.

**Why it matters**: API-2: a type that encodes an invariant must enforce it, or every consumer re-checks. Here the re-check exists (in `Mailer::send`) and the recipients are parsed on every send instead of once.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 `EmailReceiver` can only be built through a validating path (`#[serde(try_from)]` or private fields plus constructor), and holds parsed recipients (e.g. `Vec<lettre::message::Mailbox>` or `Address`)
- [x] #2 `Mailer::send` no longer re-parses or fails on recipient syntax
- [x] #3 `Matcher` and `NamedReceiver` fields carrying a validated value are private with accessors, or the validation is documented as not an invariant

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.04; parent link cleared at triage so the finding can join a wave.

Wave TASK-0157: EmailReceiver built via #[serde(try_from = EmailDef)], holds Vec<lettre::Address>, fields private with accessors; Mailer::send takes &[Address] and no longer parses. Matcher fields private (Matcher::new + name/op/value), NamedReceiver fields pub(crate) with name()/receiver().

<!-- SECTION:NOTES:END -->
