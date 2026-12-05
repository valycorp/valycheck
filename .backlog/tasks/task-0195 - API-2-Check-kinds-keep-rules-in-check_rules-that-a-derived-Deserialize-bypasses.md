---
id: TASK-0195
title: 'API-2: Check kinds keep rules in check_rules() that a derived Deserialize bypasses'
status: To Do
assignee: []
created_date: '2026-12-04 23:48'
updated_date: '2026-12-05 10:16'
labels:
  - code-review-rust
  - api
dependencies: []
parent_task_id: 'TASK-0224'
modified_files:
  - crates/core/src/check.rs
  - crates/core/src/check/push.rs
  - crates/core/src/check/websocket.rs
  - crates/core/src/check/database.rs
  - crates/core/src/check/mqtt.rs
priority: medium
ordinal: 1000
dedup_key: 'API-2:crates/core/src/check.rs:Check'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/core/src/check.rs:37 (derive on Check), crates/core/src/check.rs:105-123 (check_rules), crates/core/src/check.rs:137 (url_scheme), crates/core/src/check/push.rs:13-17 and :31 (pub token, MIN_TOKEN_LEN rule), crates/core/src/check/websocket.rs:16-25 and :55 (pub url/headers, handshake-header rule), crates/core/src/check/database.rs:13-17 and :55-59 (pub url), crates/core/src/check/mqtt.rs:18-22 (pub url)`

**What**: `Check` and the kinds `PushCheck`, `WebSocketCheck`, `DatabaseCheck`, `RedisCheck` and `MqttCheck` derive `Deserialize` with public `String` fields, while their invariants (URL scheme per kind, no WebSocket handshake header overridden, push token of at least `PushCheck::MIN_TOKEN_LEN` characters) live in a separate `Check::check_rules()` that only `TryFrom<MonitorDef>` and the web form call. Deserializing a `Check` directly, or writing a struct literal, yields a value that breaks them. The crate already moved the MQTT topic rules and the SMTP expiry-needs-TLS rule into types (`MqttSubscription`, `SmtpSecurity`, both behind `#[serde(try_from)]`); these kinds were left behind, and the doc on `check_rules` (check.rs:98-100) says only the *other* kinds' rules cannot be broken.

**Why it matters**: API-2: a derived `Deserialize` or a `pub` field walks around the validating step, so the invariant is void for exactly the input that needed checking. Concretely, `crates/store/src/monitors.rs:55` rebuilds every stored monitor with `serde_json::from_str::<Check>` and never calls `check_rules()`, so a row that was edited, restored or written by an older version reaches the scheduler with a wrong-scheme URL, a replaced `Sec-WebSocket-Key` header or a guessable push token. It also contradicts AGENTS.md principle 3 (types carry the rules; configuration is parsed into types once, at the edge).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 A `Check` of any kind that breaks one of today's `check_rules` rules cannot be produced by `serde` deserialization of `Check` alone (for example a `postgres` check with a `mysql://` URL, a `websocket` check with a `Connection` header, a `push` check with a 5-character token), covered by tests that deserialize `Check` directly from TOML and JSON
- [ ] #2 The rules are enforced by the field types or by `#[serde(try_from = ...)]` on the kinds, following the existing `MqttSubscription` / `SmtpSecurity` pattern, and the fields that carry them are no longer freely constructible `pub String`s
- [ ] #3 Rule errors still show URLs through `redact_url` and never show the push token
- [ ] #4 `Check::check_rules` either disappears or its doc no longer lists rules a built value can break
<!-- AC:END -->
