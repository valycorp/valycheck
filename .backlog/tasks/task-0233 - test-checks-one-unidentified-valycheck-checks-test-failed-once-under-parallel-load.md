---
id: TASK-0233
title: 'test(checks): one unidentified valycheck-checks test failed once under parallel load'
status: Triage
assignee: []
created_date: '2026-12-05 10:38'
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
