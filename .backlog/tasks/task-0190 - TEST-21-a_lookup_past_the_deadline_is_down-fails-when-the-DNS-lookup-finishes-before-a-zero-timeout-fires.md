---
id: TASK-0190
title: 'TEST-21: a_lookup_past_the_deadline_is_down fails when the DNS lookup finishes before a zero timeout fires'
status: Done
assignee: []
created_date: '2026-12-02 22:00'
updated_date: '2026-12-02 22:27'
labels:
  - code-review-rust
  - test
dependencies: []
parent_task_id: 'TASK-0193'
modified_files:
  - crates/checks/src/ping.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/checks/src/ping.rs:301` (`a_lookup_past_the_deadline_is_down`), `crates/checks/src/ping.rs:170` (`resolve`)

**What**: The test resolves `valycheck-test.invalid` with `Duration::ZERO` and asserts the reason is `lookup of … timed out after 0ns`. `resolve` wraps `lookup_host` in `tokio::time::timeout`, which polls the inner future before the deadline on every poll, and a zero-length tokio sleep is only Ready once the timer driver has ticked (millisecond granularity). `lookup_host` runs on a blocking thread; when the resolver answers NXDOMAIN fast enough, the lookup completes before the timer fires and `resolve` returns `ResolveError::Lookup` instead of `TimedOut`. CI run 46977410145 (PR #61, a backlog-only change) failed this way:

```
left: "cannot resolve valycheck-test.invalid: failed to lookup address information: Name or service not known"
```

It passes locally and passed on main's CI an hour earlier.

**Why it matters**: TEST-21 / flakiness: the `rust / qa` gate fails at random on unrelated PRs, depending on how fast the runner's resolver answers.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 The deadline test no longer races a real DNS lookup: e.g. the lookup is injected behind a seam the test replaces with a future that never completes, or the test uses a paused clock with a lookup that cannot finish first
- [x] #2 The test still asserts the exact `timed out after` reason and `latency == None`
- [x] #3 The test passes repeatedly under `cargo test` (e.g. 200 iterations) with no network dependency

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Injected the lookup behind resolve_with(host, timeout, lookup); the deadline test passes std::future::pending(), so only the zero timeout can end it. Verified: ops verify and ops test clean in the wave worktree; the test passed 200/200 runs of cargo test -p valycheck-checks --lib.
<!-- SECTION:NOTES:END -->
