---
id: TASK-0259
title: 'READ-11: numeric limits pinned to external systems are repeated as literals in error text and docs'
status: Done
assignee: []
created_date: '2026-12-05 20:08'
updated_date: '2026-12-06 09:55'
labels:
  - code-review-rust
  - structure
dependencies: []
parent_task_id: 'TASK-0300'
modified_files:
  - crates/core/src/check/snmp.rs
  - crates/core/src/check/mqtt.rs
  - crates/core/src/check/docker.rs
  - crates/core/src/assertion.rs
priority: low
ordinal: 1000
dedup_key: 'READ-11:crates/core/src/check:limit_literals'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**:
- `crates/core/src/check/snmp.rs:111` (`Oid::from_str`): the check reads `Self::MAX_ARCS` (`:85`) and the message says "it has more than 128 arcs"; the type doc (`:91`) repeats 128, and the test at `:170` asserts on the literal
- `crates/core/src/check/mqtt.rs:133-134` (`topic_rules`): the check reads `u16::MAX` and the message says "is longer than 65535 bytes"; there is no named const and nothing says the number is MQTT's topic-length limit (MQTT-4.7.3-1)
- `crates/core/src/check/docker.rs:58-59` (`ContainerName::from_str`): `255` appears only as a literal in the check and the message; the type doc (`:25`) is the one place that says it is Docker's rule
- `crates/core/src/assertion.rs:109,112` (`parse_code`): `100..=599` is written out in the check and again as text in "outside 100-599", beside the `CLASSES` table (`:80-81`) that encodes the same bounds

**What**: Each limit is enforced from one spelling and described from another. In three of the four the enforced value is a named const or a std constant and the text is a copy of it; in the fourth neither is named.

**Why it matters**: READ-11: a limit pinned to an external system (Docker's name rule, MQTT's topic length, SNMP's OID length, HTTP's status-code range) should be a named const whose doc says what it is pinned to, and the message should be built from that const. As written, changing a limit leaves the message, the doc or the test asserting the old number, and the Docker limit has no single place that says where it comes from. Low, mechanical.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Each limit is a named const with a doc naming the external rule it is pinned to: Oid::MAX_ARCS, a MQTT topic-length const (u16::MAX), a ContainerName max length (255, Docker's name rule), and one place for the HTTP status-code bounds shared by parse_code and CLASSES
- [x] #2 Error messages and type docs that state a limit are built from the const (format! with the const), not written as a literal; the tests that match those messages assert against the const

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Named consts: Oid::MAX_ARCS (existing), MqttSubscription::MAX_TOPIC_BYTES (u16::MAX), ContainerName::MAX_LEN (255), StatusRange::MIN_CODE/MAX_CODE (100/599, used by parse_code and the first and last CLASSES rows). Messages are format!-ed from them; type docs link to them; the snmp, docker and status-range tests assert against the consts. No existing test matched the MQTT topic-length message.
<!-- SECTION:NOTES:END -->
