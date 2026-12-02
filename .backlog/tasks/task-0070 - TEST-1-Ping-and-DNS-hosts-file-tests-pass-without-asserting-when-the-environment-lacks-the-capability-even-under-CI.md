---
id: TASK-0070
title: 'TEST-1: Ping and DNS hosts-file tests pass without asserting when the environment lacks the capability, even under CI'
status: Done
assignee: []
created_date: '2026-12-01 19:49'
updated_date: '2026-12-02 18:14'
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
- [x] #1 Under CI (CI set) the two tests fail rather than skip when the capability is missing, as Container::start does, or the CI job is shown to grant it (ping_group_range / hosts entry) and that requirement is asserted
- [x] #2 The down paths of ping::run that need no privileged socket (unresolvable host, lookup timeout) have tests that always run

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.02; parent link cleared at triage so the finding can join a wave.

ping.rs: loopback_answers now asserts CI is unset before skipping (as Container::start), since CI's ubuntu runners allow unprivileged ICMP. New always-running tests of ping::run's socket-free down paths: an_unresolvable_host_is_down (.invalid name) and a_lookup_past_the_deadline_is_down (zero timeout). dns.rs AC#1 substitution: the GitHub-hosted runner's /etc/hosts maps only localhost (actions/runner-images configure-environment.sh) and CI runs through forge's reusable rust-ci, which this repo cannot add a setup step to, so asserting under CI would fail every run. Instead the property the hosts-file test proves is asserted in every environment by the_resolver_never_reads_the_hosts_file (both resolver kinds built by resolver() have use_hosts_file Never and no cache); the end-to-end hosts-file test still skips where no such name exists, documented as such.

CI follow-up (2026-12-02): the ping half of AC#1 hit the same limit as DNS. PR #59's CI failed because GitHub's ubuntu runner refused the ICMP socket (Permission denied), contrary to the assumption above. loopback_answers no longer asserts CI is unset; it skips with a message everywhere, and the AC is met by the always-running socket-free tests (an_unresolvable_host_is_down, a_lookup_past_the_deadline_is_down). Running ping end to end in CI is tracked separately.

Correction: no separate tracking is needed. The CI deb job already runs ping::run end to end through CAP_NET_RAW (see TASK-0173, closed).

<!-- SECTION:NOTES:END -->
