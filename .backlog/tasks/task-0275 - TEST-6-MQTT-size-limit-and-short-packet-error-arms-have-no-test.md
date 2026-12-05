---
id: TASK-0275
title: 'TEST-6: MQTT size limit and short-packet error arms have no test'
status: To Do
assignee: []
created_date: '2026-12-05 20:12'
updated_date: '2026-12-05 20:30'
labels:
  - code-review-rust
  - test
dependencies: []
parent_task_id: 'TASK-0302'
modified_files:
  - crates/checks/src/mqtt.rs
priority: low
ordinal: 1000
dedup_key: 'TEST-6:crates/checks/src/mqtt.rs:wait_for_message'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/checks/src/mqtt.rs:347-378` (`read`), `:183-210` (`conversation`), `:214-237` (`wait_for_message`)

**What**: The MQTT reader's limits and short-packet arms have no test. None of these down reasons is produced by any test:
- `Error::Oversized` (`mqtt.rs:372-374`): a remaining length over `MAX_PACKET`. The limit on what a broker can make the check allocate is not exercised.
- `Error::MalformedLength` (`:369-371`): four length bytes that all keep the continuation bit set.
- `Error::ShortConnack` (`:197-201`) and `Error::ShortSuback` (`:222-226`): a one-byte CONNACK, a SUBACK without a return code.
- `Error::MalformedPublish` (`:228`): a PUBLISH whose topic length runs past its body. `payload` is unit-tested for `None` (`:605`), but the arm that turns it into a down outcome is not.
- `Error::Send` / `Error::Read` (`:333-342`, `:351-357`): a broker that closes or resets mid-exchange.

**Why it matters**: These arms are what keeps a broken or hostile broker from hanging the check or being reported up. `broker(replies)` already writes raw bytes for each packet it reads, so each case is one reply vector: `[0x30, 0xFF, 0xFF, 0x40]` for oversize, `[0x30, 0x80, 0x80, 0x80, 0x80]` for the malformed length, `[0x20, 0x01, 0x00]` for the short CONNACK, `[0x90, 0x02, 0x00, 0x01]` for the short SUBACK, and `[0x30, 0x03, 0x00, 0x05, 0x61]` for the malformed PUBLISH. `Error::FieldTooLong` and `Error::PacketTooLarge` need a field over 65535 bytes and are not reachable from the check's own packets; they are left out.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 A test produces each of `Oversized`, `MalformedLength`, `ShortConnack`, `ShortSuback` and `MalformedPublish` through `mqtt::run` against the `broker` fixture and asserts the reason text
- [ ] #2 A test covers the broker closing the connection between the check's packets (`Send` or `Read`) and asserts the reason
- [ ] #3 The TLS tests of smtp, redis, mqtt, websocket and http pass with unchanged expectations
<!-- AC:END -->
