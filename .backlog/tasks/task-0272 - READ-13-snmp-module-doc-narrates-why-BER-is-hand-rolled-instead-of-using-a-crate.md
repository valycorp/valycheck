---
id: TASK-0272
title: 'READ-13: snmp module doc narrates why BER is hand-rolled instead of using a crate'
status: Done
assignee: []
created_date: '2026-12-05 20:11'
updated_date: '2026-12-05 20:45'
labels:
  - code-review-rust
  - readability
dependencies: []
parent_task_id: 'TASK-0301'
modified_files:
  - crates/checks/src/snmp.rs
priority: low
ordinal: 1000
dedup_key: 'READ-13:crates/checks/src/snmp.rs:snmp'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/checks/src/snmp.rs:4-5` (module doc)

**What**: The module doc explains why the check encodes and decodes BER itself: "one request shape and the value types of RFC 3416 are far less code than an SNMP crate's tree". That is the reasoning behind a decision, not a description of what the module is; it would be deleted verbatim by someone who joined after the decision.

**Why it matters**: Design rationale belongs in the PR description or an ADR. In the module doc it goes stale (a different crate, or a second request shape, makes it wrong) while still reading as authority. What a reader of the module needs is the end state: the check implements SNMP v2c `GET` itself, over these value types, and depends on no SNMP crate. The sentence can simply be reworded to say that.

**Not filed, for triage's information**: `redis.rs:4-5`, `smtp.rs:4-7` and `mqtt.rs:5-8` carry a similar "speaks just enough .. so it needs no client library" sentence. Those describe the scope of what is implemented and read as an end state, so they are left alone here.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 The `snmp` module doc states what the module does and does not depend on (SNMP v2c `GET`, RFC 3416 value types, no SNMP crate) without the comparison with an SNMP crate's tree
- [x] #2 `oids_round_trip_through_ber` and `any_oid_round_trips` pass unchanged
- [x] #3 The existing expiry tests (`rediss_follows_the_tls_policy_and_records_the_expiry`, `mqtts_keeps_the_certificate_expiry_when_the_broker_refuses`, `wss_reports_the_certificate_and_follows_the_tls_policy`) pass with unchanged expectations

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Fixed in TASK-0301: the snmp module doc now states the end state (BER encoded and decoded here, the GET request and the RFC 3416 value types, no SNMP crate) without the comparison with an SNMP crate's tree. Docs only; the OID round-trip and expiry tests are untouched and pass.
<!-- SECTION:NOTES:END -->
