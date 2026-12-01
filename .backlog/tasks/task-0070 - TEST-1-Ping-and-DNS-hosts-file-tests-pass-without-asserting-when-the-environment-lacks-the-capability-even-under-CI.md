---
id: TASK-0070
title: 'TEST-1: Ping and DNS hosts-file tests pass without asserting when the environment lacks the capability, even under CI'
status: To Do
assignee: []
created_date: '2026-12-01 19:49'
updated_date: '2026-12-01 22:06'
labels:
  - code-review-rust
  - test-quality
dependencies: []
parent_task_id: 'TASK-0155'
modified_files:
  - crates/checks/src/ping.rs
  - crates/checks/src/dns.rs
priority: low
ordinal: 1000
dedup_key: 'TEST-1:crates/checks/src/ping.rs:loopback_answers'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/checks/src/ping.rs:146-159` (`loopback_answers`), `crates/checks/src/dns.rs:267-279` (`hosts_file_does_not_answer_for_the_server`)

**What**: Both tests detect a missing capability (no ICMP socket permitted; no non-localhost IPv4 name in `/etc/hosts`), print `skipped: ...` with `eprintln!` and `return`, so they are reported as passed with no assertion run. `loopback_answers` is the only test that drives `ping::run` end to end (socket, pinger, reply classification, mean). The crate already has the stricter pattern for the same situation: `container.rs:28-35` asserts that `CI` is unset before skipping, so CI cannot skip silently.

**Why it matters**: If the CI runner does not permit ICMP sockets, the ping check's only integration test is green forever while testing nothing, and a regression in `ping::run` ships unnoticed. A minimal container image without a suitable hosts entry does the same to the DNS test.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Under CI (CI set) the two tests fail rather than skip when the capability is missing, as Container::start does, or the CI job is shown to grant it (ping_group_range / hosts entry) and that requirement is asserted
- [ ] #2 The down paths of ping::run that need no privileged socket (unresolvable host, lookup timeout) have tests that always run
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.02; parent link cleared at triage so the finding can join a wave.
<!-- SECTION:NOTES:END -->
