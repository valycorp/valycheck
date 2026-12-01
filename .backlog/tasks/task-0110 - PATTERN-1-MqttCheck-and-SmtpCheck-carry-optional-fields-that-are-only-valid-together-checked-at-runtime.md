---
id: TASK-0110
title: 'PATTERN-1: MqttCheck and SmtpCheck carry optional fields that are only valid together, checked at runtime'
status: Done
assignee: []
created_date: '2026-12-01 19:50'
updated_date: '2026-12-01 22:25'
labels:
  - code-review-rust
  - patterns
dependencies: []
parent_task_id: 'TASK-0158'
modified_files:
  - crates/core/src/check.rs
priority: low
ordinal: 1000
dedup_key: 'PATTERN-1:crates/core/src/check.rs:MqttCheck'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/core/src/check.rs:381-400` and `:407-413` (`MqttCheck`), `crates/core/src/check.rs:630-639` and `:655-660` (`SmtpCheck`)

**What**:
- `MqttCheck { topic: Option<String>, contains: Option<String> }`: `contains` "needs `topic`"; `(None, Some(_))` is representable and rejected only by `topic_rules` at validation time.
- `SmtpCheck { tls: SmtpTls, certificate: TlsPolicy, min_cert_days: Option<u16> }`: `min_cert_days` "needs TLS"; `(SmtpTls::None, Some(_))` is representable and rejected only by `SmtpCheck::check_rules` (and `certificate` is meaningless with `SmtpTls::None`, unchecked).

Both rules sit behind `Check::check_rules`, which is itself applied by convention (see the CL-3 finding on `Monitor`), so code in `crates/checks` that consumes these structs must either trust that the call happened or handle the impossible pair.

**Why it matters**: PATTERN-1: an optional field sitting beside the data that gates it makes a meaningless combination reachable from any config file; collapsing the pair into one nested value (`subscribe: Option<Subscription { topic, contains: Option<String> }>`; `SmtpTls::{Starttls,Tls}` carrying the certificate options) makes it unconstructible. The TOML shape can be kept flat with a private `*Def` struct and `#[serde(try_from)]`, as `Monitor` already does.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 An `MqttCheck` with `contains` but no `topic` cannot be constructed (nested type, or `serde(try_from)` from a flat def struct); the topic-filter grammar check moves with it
- [x] #2 An `SmtpCheck` with `min_cert_days` but `tls = "none"` cannot be constructed
- [x] #3 The TOML written by users and by `Serialize` is unchanged, and the existing error messages for both cases are preserved

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.03; parent link cleared at triage so the finding can join a wave.

Fixed in wave TASK-0158: MqttCheck.subscription: Option<MqttSubscription> (topic validated in MqttSubscription::new/from_parts) and SmtpCheck.security: SmtpSecurity (SmtpSecurity::new refuses min_cert_days without TLS). TOML stays flat via private MqttDef/SmtpDef with serde(try_from, into); field order and messages unchanged.

<!-- SECTION:NOTES:END -->
