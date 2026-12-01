---
id: TASK-0065
title: 'ASYNC-6: Ping check has no overall deadline; a run can last count x timeout (up to 255 x 10s)'
status: Done
assignee: []
created_date: '2026-12-01 19:49'
updated_date: '2026-12-01 22:29'
labels:
  - code-review-rust
  - async
dependencies: []
parent_task_id: 'TASK-0154'
modified_files:
  - crates/checks/src/ping.rs
priority: low
ordinal: 1000
dedup_key: 'ASYNC-6:crates/checks/src/ping.rs:run'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/checks/src/ping.rs:34-65`

**What**: `run` applies `timeout` to the lookup and then to each echo separately, sending `check.count` requests one after the other. `PingCheck::count` is a `NonZeroU8` with no upper bound in `valycheck-core` (`crates/core/src/check.rs:245-251`), and `lib.rs` passes `DEFAULT_TIMEOUT` (10s). Against a host that does not answer, one run therefore takes up to `count x 10s`: 30s for count = 3, about 42 minutes for count = 255. Every other check kind bounds the whole run by one timeout; `valycheck_checks::run` is awaited by the scheduler (`src/scheduler.rs:70`) with no outer timeout of its own visible there.

**Why it matters**: The down outcome for an unreachable host is delayed by the full `count x timeout`, which can exceed the monitor's interval, so detection latency grows with a setting that reads as "how many packets". The run also continues sending after the verdict is already decided in the common all-lost case.

<!-- scan confidence: candidates to inspect -->
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 A ping run is bounded by one overall deadline (or count is capped so count x timeout stays within a documented bound)
- [x] #2 The down reason for a run cut short by the overall deadline says so, with how many requests were sent
- [x] #3 The doc comment on ping::run and DEFAULT_TIMEOUT states the worst-case duration of a run

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.02; parent link cleared at triage so the finding can join a wave.

ping::run now has one deadline (timeout from the start, lookup included); each echo waits an equal share of the time left (min 1s while that much is left) and none is sent after the deadline. Down reason when cut short: "no reply from <ip> within <timeout>: the deadline passed after N of M echo request(s): <err>". Docs on ping::run and DEFAULT_TIMEOUT state the worst case (timeout plus opening the socket). Unit tests cover echo_wait and the cut-short reason.

<!-- SECTION:NOTES:END -->
