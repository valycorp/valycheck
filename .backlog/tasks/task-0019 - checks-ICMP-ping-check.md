---
id: TASK-0019
title: 'checks: ICMP ping check'
status: To Do
assignee: []
created_date: '2026-11-28 20:48'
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
- [ ] #1 Ping to 127.0.0.1 works in CI or the test is gated with a clear skip reason
- [ ] #2 Permission failure yields a Down outcome with an actionable message
<!-- AC:END -->
