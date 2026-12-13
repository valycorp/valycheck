---
id: TASK-0338
title: 'CONC-10: dns SYSTEM static caches the system resolver config, a failed read included, until restart'
status: Done
assignee: []
created_date: '2026-12-12 17:27'
updated_date: '2026-12-12 23:29'
labels:
  - code-review-rust
  - concurrency
dependencies: []
parent_task_id: 'TASK-0361'
modified_files:
  - crates/checks/src/dns.rs
priority: medium
ordinal: 1000
dedup_key: 'CONC-10:crates/checks/src/dns.rs:SYSTEM'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/checks/src/dns.rs:37` (static `SYSTEM`), used by `system_builder` at `crates/checks/src/dns.rs:100-105`

**What**: `static SYSTEM: LazyLock<Result<(ResolverConfig, ResolverOpts), NetError>>` reads the system resolver configuration once per process and keeps the result for the life of the process, the `Err` case included. Two consequences:

- A read that fails once (`/etc/resolv.conf` missing or unreadable when the first DNS check runs, for instance while a container's network is still coming up) is cached as `Err`, so every later DNS check without an explicit `resolver` is down with "cannot set up the DNS resolver" until valycheck is restarted.
- A configuration that changes while valycheck runs (DHCP renewal, VPN up or down, a rewritten `resolv.conf`) is never picked up, so those checks keep asking name servers that may no longer exist and report down for a reason that is valycheck's own stale state.

The first use also runs the blocking read on an executor thread, which the item's own doc comment says must not happen per check; it still happens once.

The doc comment on `SYSTEM` names this cost as accepted. It is filed so triage can decide whether it stays accepted: the state is correctness-relevant (CONC-10, second paragraph: a static used as more than a pure optimisation), not a memoised table whose stale copy is still correct.

**Why it matters**: A monitor that reports DNS checks down because of its own cached state raises false alarms, and the only recovery is a restart that nothing in the down reason asks for.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 A failed read of the system resolver configuration is not cached: a later DNS check reads it again
- [x] #2 A changed system resolver configuration is picked up without a restart (re-read on a bounded interval or on file change), or the decision to keep the process-lifetime cache is recorded with the down reason telling the admin to restart
- [x] #3 The read does not block an executor thread (spawn_blocking or equivalent)
- [x] #4 A test covers a failed first read followed by a successful one

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0327.02; parent link cleared at triage so the wave can own it.

Removed the SYSTEM LazyLock: dns::system_conf reads the system resolver configuration afresh for every DNS check that uses it, on the blocking pool (spawn_blocking in system_builder), so a failed read is never kept and a changed resolv.conf is used by the next check (AC2 met by re-reading per check, interval zero). resolver() takes the reader as a fn pointer; test a_failed_system_read_is_retried_by_the_next_check covers a failed read followed by a good one.

<!-- SECTION:NOTES:END -->
