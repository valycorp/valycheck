---
id: TASK-0340
title: 'DUP-3: four hand-written "host:port" formats print an IPv6 address without brackets in down reasons'
status: Done
assignee: []
created_date: '2026-12-12 17:27'
updated_date: '2026-12-12 23:29'
labels:
  - code-review-rust
  - duplication
dependencies: []
parent_task_id: 'TASK-0361'
modified_files:
  - crates/checks/src/endpoint.rs
  - crates/checks/src/tcp.rs
  - crates/checks/src/smtp.rs
  - crates/checks/src/snmp.rs
priority: low
ordinal: 1000
dedup_key: 'DUP-3:crates/checks/src/endpoint.rs:Endpoint::connect'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/checks/src/endpoint.rs:185` (`Endpoint::connect`), `crates/checks/src/tcp.rs:17` (`run`), `crates/checks/src/smtp.rs:146` (`session`), `crates/checks/src/snmp.rs:81` (`run`)

**What**: Each of the four sites builds the address it names in a down reason with its own `format!("{}:{}", host, port)` (or `{host}:{port}`). The host is held without brackets in every case: `Endpoint::parse` strips them (`crates/checks/src/endpoint.rs:163`), and the others pass the host straight to `TcpStream::connect((host, port))` / `lookup_host((host, port))`, which only accept an unbracketed IPv6 literal. So for an IPv6 target the reason reads `connecting to ::1:6379 failed` or `asking 2001:db8::1:161 for ... failed`, where the port cannot be told from the last group of the address.

The tests only assert the reason for IPv4 targets (for example `crates/checks/src/tcp.rs:85`), so the IPv6 form is not pinned anywhere.

**Why it matters**: The down reason is what the admin reads to find the failing target; an ambiguous address is the kind of thing a shared helper fixes once for the Redis, MQTT, WebSocket, TCP, SMTP and SNMP checks instead of four times (DUP-3, DUP-5).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 One helper formats a host and port for down reasons, writing an IPv6 literal in brackets ([::1]:6379)
- [x] #2 endpoint.rs, tcp.rs, smtp.rs and snmp.rs use it
- [x] #3 A test asserts the reason of a failed check against an IPv6 literal target

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0327.02; parent link cleared at triage so the wave can own it.

New crate module quote with quote::address(host, port), bracketing an IPv6 literal ([::1]:6379). endpoint.rs, tcp.rs, smtp.rs and snmp.rs use it. Tests: quote unit tests, and tcp::an_ipv6_target_is_named_in_brackets asserts the reason of a failed check against ::1.

<!-- SECTION:NOTES:END -->
