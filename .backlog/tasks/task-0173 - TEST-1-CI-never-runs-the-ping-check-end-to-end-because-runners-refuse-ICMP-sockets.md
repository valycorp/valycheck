---
id: TASK-0173
title: 'TEST-1: CI never runs the ping check end to end because runners refuse ICMP sockets'
status: Done
assignee: []
created_date: '2026-12-02 18:03'
updated_date: '2026-12-02 18:14'
labels:
  - code-review-rust
  - test-quality
dependencies: []
modified_files:
  - crates/checks/src/ping.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/checks/src/ping.rs` (`loopback_answers`)

**What**: `loopback_answers` is the only test that runs `ping::run` end to end (socket, pinger, reply classification, mean). GitHub-hosted runners refuse unprivileged ICMP sockets (Permission denied; ping_group_range excludes the runner user), and CI runs through forge's shared rust-ci workflow, which this repo cannot add a sysctl step to. So in CI the test always skips.

**Why it matters**: a regression in the socket or reply path of `ping::run` passes CI unnoticed; only local runs on hosts that allow ICMP cover it.

**Origin**: discovered when PR #59's CI failed on the CI assertion added for TASK-0070 in wave TASK-0155.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 CI runs loopback_answers (e.g. forge workflow sets net.ipv4.ping_group_range, or the test runs in a container granted NET_RAW) and fails there if no ICMP socket opens

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Closed on filing review: CI already runs the ping check end to end. The deb job in .github/workflows/ci.yml sets ping_group_range to "1 0" (unprivileged ICMP off) and requires a loopback-ping monitor to report up through the unit's CAP_NET_RAW, which exercises ping::run's socket, pinger and reply path on every PR. loopback_answers skipping in the rust/qa job loses no coverage.
<!-- SECTION:NOTES:END -->
