---
id: TASK-0233
title: 'test(checks): one unidentified valycheck-checks test failed once under parallel load'
status: Done
assignee: []
created_date: '2026-12-05 10:38'
updated_date: '2026-12-05 13:41'
labels:
  - test
  - flaky
dependencies: []
modified_files:
  - crates/checks/src
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
During the code-review run of 2026-12-05 (wave19 runner, TASK-0224), one `ops test` run failed in `valycheck-checks` while three other wave worktrees were building and testing on the same machine. The failing test was not identified. The full suite then passed twice and that crate's tests passed four times in a row, and the final `ops test` on the integration branch passed.

Likely a timing-sensitive test (real sockets, timeouts) that flakes under CPU contention.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 The flaky test is identified, e.g. by running the valycheck-checks suite repeatedly under load
- [ ] #2 Its timing dependence is removed or its timeout widened with a stated reason
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Not reproduced. The valycheck-checks test binary passed 288 runs: 80 at 8 in parallel, 192 at 32 in parallel, and 16 at 16 in parallel with all 12 cores saturated by busy loops. The wave19 worktree that saw the failure was branched from d62336e, before wave25 (ce0e8dc, TASK-0204) replaced an_unresolvable_host_is_down, which asked the system resolver with a 10s deadline and failed on a timed-out lookup. That test was the suite's only dependence on the environment and is the likely culprit; it no longer exists. AC #1 is met by inference only, so ACs are left unchecked. Reopen if a checks test fails again, with the test name.
<!-- SECTION:NOTES:END -->
