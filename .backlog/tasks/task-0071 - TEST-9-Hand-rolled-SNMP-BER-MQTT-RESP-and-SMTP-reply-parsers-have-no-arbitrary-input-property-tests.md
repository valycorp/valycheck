---
id: TASK-0071
title: 'TEST-9: Hand-rolled SNMP BER, MQTT, RESP and SMTP reply parsers have no arbitrary-input property tests'
status: Done
assignee: []
created_date: '2026-12-01 19:49'
updated_date: '2026-12-01 22:39'
labels:
  - code-review-rust
  - test-quality
dependencies: []
parent_task_id: 'TASK-0155'
modified_files:
  - crates/checks/src/snmp.rs
  - crates/checks/src/mqtt.rs
  - crates/checks/src/smtp.rs
  - crates/checks/src/redis.rs
  - crates/checks/Cargo.toml
priority: low
ordinal: 1000
dedup_key: 'TEST-9:crates/checks/src/snmp.rs:response'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/checks/src/snmp.rs:193-216` (`response`), `crates/checks/src/snmp.rs:302-353` (`decode_oid`, `decode_integer`, `decode_unsigned`), `crates/checks/src/snmp.rs:371-403` (`Reader`), `crates/checks/src/mqtt.rs:200-204` (`payload`), `crates/checks/src/mqtt.rs:305-336` (`read`), `crates/checks/src/smtp.rs:235-244` (`parse_line`), `crates/checks/src/redis.rs:126-155` (`expect`)

**What**: The crate decodes four wire formats by hand from bytes sent by the monitored peer. Tests are example-based: fixed datagrams, fixed packets and a table of reply lines. There is an encode/decode pair with an obvious round-trip property (`encode_oid`/`decode_oid`, `integer`/`decode_integer`, `tlv`/`Reader::read`, `packet`/`read`) and no property test over them; `proptest` is already a workspace dependency (used by `valycheck-core`) but not a dev-dependency here.

**Why it matters**: These parsers take untrusted input with a large space of edge cases (long-form lengths, truncated values, sign extension, the 0..40/40..80 first-subidentifier split, 4-byte MQTT remaining length). "Never panics on arbitrary bytes" and "decode(encode(x)) == x" are exactly the cases TEST-9 names as highest value; clippy's indexing lints make a panic unlikely but do not check that the decoders are correct inverses.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 proptest is a dev-dependency of valycheck-checks (inherited from the workspace)
- [x] #2 Round-trip properties cover encode_oid/decode_oid, integer/decode_integer and tlv/Reader::read in snmp.rs and packet/read in mqtt.rs
- [x] #3 A property feeds arbitrary bytes to snmp::response, mqtt::payload and smtp::parse_line and asserts they return without panicking

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.02; parent link cleared at triage so the finding can join a wave.

proptest added as a dev-dependency of valycheck-checks (workspace). Properties: snmp any_oid_round_trips, any_integer_round_trips, any_tlv_round_trips (up to 70k bytes, so every length form), any_datagram_is_read_without_panicking, any_corrupted_response_is_read_without_panicking; mqtt any_packet_round_trips (packet/read, up to 3-byte remaining lengths), any_publish_body_is_read_without_panicking; smtp any_line_parses_without_panicking (also checks a parsed line reassembles); redis any_reply_is_judged (expect never panics or hangs on arbitrary replies, accepts only +PONG).

<!-- SECTION:NOTES:END -->
