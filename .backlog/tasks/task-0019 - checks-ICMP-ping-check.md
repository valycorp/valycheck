---
id: TASK-0019
title: 'checks: ICMP ping check'
status: Done
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-28 22:32'
labels:
  - phase-1
  - checks
dependencies:
  - TASK-0013
parent_task_id: 'TASK-0002'
modified_files:
  - crates/checks/src/ping.rs
priority: medium
ordinal: 1000
dedup_key: 'plan-p1-ping'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
surge-ping with count + timeout. Prefer unprivileged ICMP datagram sockets (Linux `net.ipv4.ping_group_range`), fall back to raw socket (CAP_NET_RAW). Clear error in the Outcome when neither is permitted. Document in README and the Docker task.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Ping to 127.0.0.1 works in CI or the test is gated with a clear skip reason
- [x] #2 Permission failure yields a Down outcome with an actionable message

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
surge-ping Client opens an ICMP datagram socket first and itself falls back to a raw socket; when both fail with PermissionDenied the outcome is down with a message naming net.ipv4.ping_group_range, CAP_NET_RAW (setcap) and Docker --cap-add NET_RAW. Up when at least one of count echoes is answered (like ping(8)'s exit status), latency is the mean RTT; each echo waits checks::DEFAULT_TIMEOUT since PingCheck has no timeout field. The loopback test uses a runtime skip (eprintln + return) when the environment permits no ICMP socket; locally it pinged 127.0.0.1 for real. Documented in README "Ping checks"; TASK-0053 already lists ping permissions.
<!-- SECTION:NOTES:END -->
