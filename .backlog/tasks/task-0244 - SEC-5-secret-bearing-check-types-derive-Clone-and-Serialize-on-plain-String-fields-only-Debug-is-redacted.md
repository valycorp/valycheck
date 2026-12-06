---
id: TASK-0244
title: 'SEC-5: secret-bearing check types derive Clone and Serialize on plain String fields; only Debug is redacted'
status: Done
assignee: []
created_date: '2026-12-05 20:08'
updated_date: '2026-12-06 10:08'
labels:
  - code-review-rust
  - security
dependencies: []
parent_task_id: 'TASK-0299'
modified_files:
  - crates/core/src/check/push.rs
  - crates/core/src/check/snmp.rs
  - crates/core/src/check/database.rs
  - crates/core/src/check/mqtt.rs
  - crates/core/src/check/websocket.rs
  - crates/core/src/check/http.rs
priority: low
ordinal: 1000
dedup_key: 'SEC-5:crates/core/src/check/push.rs:PushCheck'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/core/src/check/push.rs:17` (`PushCheck.token`), `crates/core/src/check/snmp.rs:22` (`SnmpCheck.community`), `crates/core/src/check/database.rs:55` and `:142` (`DatabaseCheck.url`, `RedisCheck.url`), `crates/core/src/check/mqtt.rs:22` (`MqttCheck.url`), `crates/core/src/check/websocket.rs:23-47` (`url`, `headers`, `send`), `crates/core/src/check/http.rs:17-23` (`url`, `headers`)

**What**: Each of these types hides its secret in `Debug` with a hand-written impl that destructures `self`, and tests pin that (TASK-0102 fixed the last derive). `Serialize` and `Clone` are derived, the secrets are plain `String` fields, and nothing on the type marks them. `serde_json::to_string(&monitor.check)` writes the push token, the SNMP community, URL passwords and header credentials in clear.

**Why it matters**: SEC-5 names `Serialize` as the half that gets forgotten. Here the redaction lives only in `Debug`, so the type cannot tell the one write that needs the secret (`crates/store/src/monitors.rs:39` persists the check as JSON) from any other serialization. I looked for a path that serializes a `Monitor` or `Check` into a response, a log line or an event today and found none (the web API builds its bodies field by field), so the exposure is latent and this is Low. What is missing is a boundary: a later `Json(&monitor)`, a config export, or a tracing field would carry the secret with nothing at the type to stop it, while the tests that guard `Debug` say nothing about `Serialize`.

**Tradeoff to decide** (record it in `plans/PLAN.md` if taken): a small secret newtype in core whose `Debug` and `Display` write `***` and whose exposing accessor is named for what it does, used for `PushCheck.token`, `SnmpCheck.community` and the credential-bearing URLs. Whether it serializes by default (storage stays as it is) or only through an explicit call is the part to decide; the second is the stronger boundary and costs the store a deliberate step. Zeroize on drop would be a further step that nothing in the workspace needs today. Keeping the current shape is defensible if the reason is written where the types are.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 A decision is recorded (plans/PLAN.md or the types' docs): adopt a secret newtype for the token, the community string and the credential-bearing URLs, or keep plain String with the reason stated
- [x] #2 If adopted: Debug, Display and any error text of the newtype show `***`, and the exposing accessor is the one way to read the value; a test asserts the Debug output of a Monitor never contains the token
- [x] #3 The stored form of a push, an SNMP and a database check still round-trips (crates/store/src/monitors.rs), and the Debug redaction tests in crates/core keep passing

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
TASK-0299: decision recorded in the types' docs: keep plain String fields with derived Serialize/Clone. The full reason is on redact_url ("Secrets are redacted when shown, not when serialized"): the serialized form is what the store persists and needs the secret; a newtype that serializes by default would mark without stopping a write, and one that does not would need a second form just for the store. Boundary stated instead: a check, or a Monitor holding one, is serialized for storage only. PushCheck, SnmpCheck, DatabaseCheck, RedisCheck, MqttCheck, WebSocketCheck and HttpCheck docs each say Serialize writes the secret in clear and link the decision. AC #2 is conditional on adopting the newtype, which was not adopted (the existing push.rs test debug_never_shows_the_token already asserts a Monitor's Debug hides the token). AC #3: ops test passes, store round-trips and core Debug redaction tests included.
<!-- SECTION:NOTES:END -->
