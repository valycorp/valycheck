---
id: TASK-0250
title: 'API-5: 46 bare #[must_use] attributes carry no message; seven sit on Option-returning functions'
status: Done
assignee: []
created_date: '2026-12-05 20:08'
updated_date: '2026-12-06 09:55'
labels:
  - code-review-rust
  - api-design
dependencies: []
parent_task_id: 'TASK-0300'
modified_files:
  - crates/core/src/step.rs
  - crates/core/src/rollup.rs
  - crates/core/src/monitor.rs
  - crates/core/src/interval.rs
  - crates/core/src/event.rs
  - crates/core/src/assert.rs
  - crates/core/src/assertion.rs
  - crates/core/src/check.rs
  - crates/core/src/check/database.rs
  - crates/core/src/check/docker.rs
  - crates/core/src/check/mqtt.rs
  - crates/core/src/check/push.rs
  - crates/core/src/check/redact.rs
  - crates/core/src/check/smtp.rs
  - crates/core/src/check/snmp.rs
  - crates/core/src/check/websocket.rs
priority: low
ordinal: 1000
dedup_key: 'API-5:crates/core/src:must_use'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: 46 bare `#[must_use]` attributes in production code (none carries a message; no `#[must_use = "..."]` exists in the crate):

- `crates/core/src/step.rs:44` (`step`)
- `crates/core/src/rollup.rs:68,74,81,98,104,169,176,186` (`len`, `is_empty`, `p95`, `counts`, `from_counts`, `uptime_percent`, `avg_latency`, `p95_latency`)
- `crates/core/src/monitor.rs:18,76,82,187,194,200,206` (`label_name`, `MonitorId::new`, `MonitorId::as_str`, `Monitor::into_parts`, `name`, `interval`, `labels`)
- `crates/core/src/interval.rs:25,37` (`new`, `as_duration`)
- `crates/core/src/event.rs:30` (`Event::monitor`)
- `crates/core/src/assert.rs:61` (`first_failure`)
- `crates/core/src/assertion.rs:85,91,97,167,177` (`StatusRange::lo`, `hi`, `contains`; `JsonPointer::as_str`, `from_legacy`)
- `crates/core/src/check.rs:83` (`Check::kind`)
- `crates/core/src/check/database.rs:84,168` (`url`)
- `crates/core/src/check/docker.rs:36,93,106` (`ContainerName::as_str`, `UnixSocket::path`, `TcpAddress::as_str`)
- `crates/core/src/check/mqtt.rs:51,115,121` (`MqttCheck::url`, `MqttSubscription::topic`, `contains`)
- `crates/core/src/check/push.rs:46,57,64` (`token`, `accepts`, `window`)
- `crates/core/src/check/redact.rs:29` (`redact_url`)
- `crates/core/src/check/smtp.rs:36,75,81,88,109` (`port`, `tls`, `certificate`, `min_cert_days`, `SmtpTls::default_port`)
- `crates/core/src/check/snmp.rs:88` (`Oid::arcs`)
- `crates/core/src/check/websocket.rs:71,78` (`url`, `headers`)

**What**: every one is the bare form. The compiler's message for it is "unused return value that must be used", which adds nothing the signature does not already show. Seven of them annotate a function that already returns `Option` (`Interval::new`, `Rollup::uptime_percent`, `avg_latency`, `p95_latency`, `LatencyHistogram::p95`, `SmtpSecurity::min_cert_days`, `MqttSubscription::contains`), where std already makes the value `#[must_use]` and the attribute is redundant.

**Why it matters**: API-5: the value of the attribute on a plain return type is saying what the caller forgot, as the action: `#[must_use = "the new health is lost if the return value is dropped"]` on `step`, `#[must_use = "a check that is not run proves nothing"]`. The crate marks a deliberate, consistent set of items, so the intent is there; only the message is missing. Low, mechanical.

Filed as one task because it is one rule and one mechanical change; triage may split it per file if that fits a wave better.

<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 No bare #[must_use] remains in crates/core/src outside test modules: each is #[must_use = "..."] with a message naming what the caller forgot, or is removed where the return type is already must_use (Option, Result)
- [x] #2 Messages are actions, not restatements of the signature (for example on step: the new health and transition are lost if the return value is dropped)

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Every bare #[must_use] in crates/core/src now carries a message (47 with the new HttpCheck::url). None was removed: the task's premise that Option is already #[must_use] in std does not hold (only Result and futures are), so dropping the attribute from the seven Option-returning functions would lose the warning and trip clippy::must_use_candidate (pedantic is on). AC #1 is met through its "with a message" branch for those.
<!-- SECTION:NOTES:END -->
