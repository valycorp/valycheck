---
id: TASK-0204
title: 'TEST-17: Ping test resolves a name through the system''s real DNS resolver'
status: Done
assignee: []
created_date: '2026-12-04 23:48'
updated_date: '2026-12-05 10:30'
labels:
  - code-review-rust
  - test
dependencies: []
parent_task_id: 'TASK-0230'
modified_files:
  - crates/checks/src/ping.rs
priority: low
ordinal: 1000
dedup_key: 'TEST-17:crates/checks/src/ping.rs:tests::an_unresolvable_host_is_down'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/checks/src/ping.rs:303`

**What**: `an_unresolvable_host_is_down` calls `run` with host `valycheck-test.invalid`, which goes through `tokio::net::lookup_host` to the machine's resolver. The test passes only if the resolver answers within 10 s with a failure or an empty answer: a resolver that is unreachable or slow yields `lookup of .. timed out after 10s`, and one that rewrites NXDOMAIN (captive portals, some ISP resolvers) yields an address and a ping attempt; both fail the assertion, and the first costs the full 10 s. The module already has the seam that makes this unnecessary: `resolve_with` takes the lookup as a future, and `a_lookup_past_the_deadline_is_down` uses it.

**Why it matters**: The result depends on the network the suite runs on, not on the code: an offline laptop, a sandboxed CI runner or a hijacking resolver turns a correct check into a red or slow test, which is the non-deterministic failure TEST-17 exists to prevent.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 The `cannot resolve ..` and `.. resolves to no address` reasons are asserted through `resolve_with` with an injected lookup (an `Err(io::Error)` and an empty iterator), each with an exact expected reason
- [x] #2 No test in `crates/checks/src/ping.rs` depends on the system resolver's answer for a non-IP host name

<!-- AC:END -->
