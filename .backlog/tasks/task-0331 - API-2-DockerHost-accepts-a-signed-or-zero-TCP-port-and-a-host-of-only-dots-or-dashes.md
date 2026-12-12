---
id: TASK-0331
title: 'API-2: DockerHost accepts a signed or zero TCP port and a host of only dots or dashes'
status: Done
assignee: []
created_date: '2026-12-12 17:26'
updated_date: '2026-12-12 23:33'
labels:
  - code-review-rust
  - api
dependencies: []
parent_task_id: 'TASK-0360'
modified_files:
  - crates/core/src/check/docker.rs
priority: low
ordinal: 1000
dedup_key: 'API-2:crates/core/src/check/docker.rs:DockerHost::from_str'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/core/src/check/docker.rs:157-166` (`DockerHost::from_str`), `crates/core/src/check/docker.rs:173-179` (`valid_tcp_host`)

**What**: The port is validated with `port.parse::<u16>().is_ok()`, and Rust's integer `FromStr` accepts a leading `+`, so `tcp://h:+2375` parses and is stored as written in `TcpAddress` (`h:+2375`). `tcp://h:0` is accepted too. `valid_tcp_host` accepts any run of letters, digits, `-`, `.` and `_`, so `tcp://...:2375` and `tcp://-:2375` pass as "a DNS name". The sibling parsers in this crate close exactly this hole: `parse_code` (`assertion.rs:107`) and `Oid::from_str` (`snmp.rs:108`) check for ASCII digits before calling `parse`, and their tests list `+200` and `1.3.+6` as refused. The `DockerHost` tests (`docker.rs:225-239`) have no such case.

**Why it matters**: `TcpAddress` is documented as "a DNS name, an IPv4 address or a bracketed IPv6 address, and a port" and is passed as it is to `TcpStream::connect` and into the request's `Host` header (`crates/checks/src/docker.rs:92-93`). Nothing dangerous can get through the character set, but the newtype admits text that is not what it says it holds, and the mistake shows up as a failed check instead of a config error.

<!-- scan confidence: candidates to inspect -->
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 tcp://h:+2375 and tcp://h:0 are refused with the existing "needs a host and a port" error; the port must be ASCII digits in 1-65535
- [x] #2 A host made only of dots or dashes, or with an empty label, is refused
- [x] #3 docker_hosts_parse_and_display_as_written lists these as bad inputs

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0327.03; parent link cleared at triage so the wave can own it.

DockerHost tcp port must be ASCII digits only and 1-65535 (valid_tcp_port); a host name must be dot-separated labels each holding a letter or digit (one trailing dot allowed), so ..., -, a..b and .h are refused. Bad inputs added to docker_hosts_parse_and_display_as_written.

<!-- SECTION:NOTES:END -->
