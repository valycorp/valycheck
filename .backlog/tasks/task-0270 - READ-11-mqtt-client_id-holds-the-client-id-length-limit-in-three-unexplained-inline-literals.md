---
id: TASK-0270
title: 'READ-11: mqtt::client_id holds the client-id length limit in three unexplained inline literals'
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
  - crates/checks/src/mqtt.rs
priority: low
ordinal: 1000
dedup_key: 'READ-11:crates/checks/src/mqtt.rs:client_id'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/checks/src/mqtt.rs:296-303` (`client_id`)

**What**: The client id is built from a wall-clock reading, a process counter and the pid with three inline literals that nothing explains: `0x9E37_79B9_7F4A_7C15` (`mqtt.rs:301`), a 64-bit mixing constant with no name and no comment; the mask `0xFFFF_FFFF_FFFF` (`:302`), which is what limits the id to 48 bits; and the width `{:012x}` (`:302`), which turns those 48 bits into 12 hex digits. The doc comment states the constraint they serve ("At most 23 letters and digits, which every MQTT 3.1.1 broker must accept") but not which literal holds it. `nanos & u128::from(u64::MAX)` and the `u64::try_from(..).unwrap_or_default()` on the next line (`:299`) are also unexplained truncation of the nanosecond reading to 64 bits.

**Why it matters**: The 23-character limit is a protocol rule (MQTT 3.1.1, the server MUST accept ids of 1 to 23 UTF-8 bytes), so the mask and the width are pinned to it: widen either one and some brokers refuse the connection, in a way no test outside `an_accepted_connection_is_up` would show. Named constants (`const ID_BITS`/`ID_HEX_DIGITS`, with the mixing constant named for what it is) make the coupling visible and let the test assert against the constant instead of the literal `33`.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 The literals in `client_id` that the 23-byte MQTT client-id limit depends on (the mask and the hex width) are named constants with a comment that names the protocol rule they are pinned to, and the mixing constant is named or commented as such
- [x] #2 `an_accepted_connection_is_up` still asserts the id's length and character set, against the named constants rather than a second copy of the numbers
- [x] #3 The existing expiry tests (`rediss_follows_the_tls_policy_and_records_the_expiry`, `mqtts_keeps_the_certificate_expiry_when_the_broker_refuses`, `wss_reports_the_certificate_and_follows_the_tls_policy`) pass with unchanged expectations

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Fixed in TASK-0301: mqtt.rs names MAX_ID_BYTES (23, MQTT-3.1.3-5), ID_PREFIX, ID_HEX_DIGITS and ID_MASK (derived from the digits), and MIX (the 64-bit golden-ratio constant), each with a comment naming what pins it; a const assert keeps prefix plus digits within MAX_ID_BYTES. an_accepted_connection_is_up now asserts the id's length and character set against those constants. The expiry tests are untouched and pass.
<!-- SECTION:NOTES:END -->
