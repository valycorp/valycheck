---
id: TASK-0173
title: 'TEST-1: CI never runs the ping check end to end because runners refuse ICMP sockets'
status: Triage
assignee: []
created_date: '2026-12-02 18:03'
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
- [ ] #1 CI runs loopback_answers (e.g. forge workflow sets net.ipv4.ping_group_range, or the test runs in a container granted NET_RAW) and fails there if no ICMP socket opens
<!-- AC:END -->
