---
id: TASK-0105
title: 'ERR-10: valycheck-core public API returns Result<_, String> in seven places'
status: Done
assignee: []
created_date: '2026-12-01 19:50'
updated_date: '2026-12-01 22:25'
labels:
  - code-review-rust
  - error-handling
dependencies: []
parent_task_id: 'TASK-0158'
modified_files:
  - crates/core/src/assert.rs
  - crates/core/src/monitor.rs
  - crates/core/src/check.rs
priority: medium
ordinal: 1000
dedup_key: 'ERR-10:crates/core:public-api'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**:
- `crates/core/src/assert.rs:73` `Assertion::evaluate -> Result<(), String>`
- `crates/core/src/assert.rs:141` `SnmpExpect::evaluate -> Result<(), String>`
- `crates/core/src/assert.rs:245` `cert_expires_after -> Result<(), String>`
- `crates/core/src/monitor.rs:42` `check_labels -> Result<(), String>`
- `crates/core/src/monitor.rs:144` `Monitor::check_rules -> Result<(), String>`
- `crates/core/src/monitor.rs:169` `impl TryFrom<MonitorDef> for Monitor { type Error = String; }`
- `crates/core/src/check.rs:79` `Check::check_rules -> Result<(), String>` (and its private helpers `url_scheme` :96, `MqttCheck::topic_rules` :407, `WebSocketCheck::check_rules` :500, `SmtpCheck::check_rules` :655)

**What**: The crate already has a proper error type for parsing (`ParseError`), but every validation and evaluation function reports failure as a bare `String`. The two families mean different things and callers cannot tell them apart: the `check_rules`/`check_labels` group is a config-validation error (consumed by `src/config.rs:328` and `crates/web/src/manage/form.rs:483`, which re-wrap the text), and the `evaluate`/`cert_expires_after` group is a "why the check is down" reason that becomes `Verdict::Down { reason }`.

**Why it matters**: ERR-10: never use `Result<T, String>`. A `String` error implements neither `std::error::Error` nor `Display`-with-source, cannot be matched on (e.g. the web form cannot attach a rule violation to the offending field, a caller cannot tell "body is not JSON" from "value mismatch"), and the "stable reason strings" contract in `Assertion::evaluate`'s docs is enforced only by string-equality tests.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Rule violations from `Monitor::check_rules`, `Check::check_rules`, `check_labels` and `TryFrom<MonitorDef>` are a named error type implementing `std::error::Error` + `Display` with the current messages
- [x] #2 Assertion/expectation failures from `Assertion::evaluate`, `SnmpExpect::evaluate` and `cert_expires_after` are a named type (or enum) whose `Display` yields the current stable reason strings
- [x] #3 No `pub` function in `valycheck-core` returns `Result<_, String>`; callers in `src/config.rs`, `crates/web` and `crates/checks` are updated
- [x] #4 Existing reason-string and error-message tests pass unchanged

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.03; parent link cleared at triage so the finding can join a wave.

Fixed in wave TASK-0158: RuleError (crates/core/src/rule.rs) for check_rules/check_labels/TryFrom<MonitorDef>, DownReason (crates/core/src/assert.rs) for evaluate/cert_expires_after. Callers in src/config.rs, crates/web and crates/checks updated. AC4: every message is unchanged; tests that compared against String now compare the error via to_string(), with the same expected text.

<!-- SECTION:NOTES:END -->
