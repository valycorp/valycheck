---
id: TASK-0390
title: 'CMT: Cut comments in binary and e2e tests'
status: Done
assignee: []
created_date: '2026-12-13 16:33'
updated_date: '2026-12-13 16:45'
labels:
  - comments
  - cleanup
dependencies: []
parent_task_id: 'TASK-0393'
modified_files:
  - src/admin.rs
  - src/app.rs
  - src/app/alerting.rs
  - src/app/tasks.rs
  - src/backup.rs
  - src/config.rs
  - src/config/tests.rs
  - src/control.rs
  - src/jobs.rs
  - src/main.rs
  - src/maintenance.rs
  - src/scheduler.rs
  - src/scheduler/tests.rs
  - src/store.rs
  - tests/cli.rs
  - tests/e2e/alerting.rs
  - tests/e2e/binary.rs
  - tests/e2e/dashboard.rs
  - tests/e2e/fixtures.rs
  - tests/e2e/harness.rs
  - tests/e2e/kinds.rs
  - tests/e2e/main.rs
  - tests/e2e/maintenance.rs
priority: low
ordinal: 1000
dedup_key: 'comments:bin-tests'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**Comment lines**: 1163 of 9181 (12.7%) across 23 files, at 1d979cd

| File | Comment lines | Total |
|------|---------------|-------|
| `src/admin.rs` | 20 | 122 |
| `src/app.rs` | 78 | 702 |
| `src/app/alerting.rs` | 221 | 1149 |
| `src/app/tasks.rs` | 18 | 150 |
| `src/backup.rs` | 65 | 439 |
| `src/config.rs` | 111 | 607 |
| `src/config/tests.rs` | 5 | 444 |
| `src/control.rs` | 30 | 234 |
| `src/jobs.rs` | 8 | 110 |
| `src/main.rs` | 16 | 145 |
| `src/maintenance.rs` | 32 | 202 |
| `src/scheduler.rs` | 222 | 958 |
| `src/scheduler/tests.rs` | 66 | 1209 |
| `src/store.rs` | 23 | 90 |
| `tests/cli.rs` | 20 | 236 |
| `tests/e2e/alerting.rs` | 25 | 315 |
| `tests/e2e/binary.rs` | 20 | 281 |
| `tests/e2e/dashboard.rs` | 18 | 216 |
| `tests/e2e/fixtures.rs` | 72 | 673 |
| `tests/e2e/harness.rs` | 40 | 349 |
| `tests/e2e/kinds.rs` | 37 | 481 |
| `tests/e2e/main.rs` | 8 | 16 |
| `tests/e2e/maintenance.rs` | 8 | 53 |

**Policy**: AGENTS.md, section "Comments".
Keep the non-obvious why; cut history, restatement, reviewer arguments, stale lists and
operator prose. Measure with `comment-cleanup`'s `scripts/comments.py measure <paths>`.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Comment lines in these files are cut by at least half
- [x] #2 No code change: the diff touches comment and blank lines only
- [x] #3 Every remaining comment says something the code does not
- [x] #4 The repo's gate passes

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Comment lines 1163 -> 508 (56% cut). check-diff ok; ops verify clean pre-merge and on integration. clap derive docs in src/config.rs kept since they are the --help text.
<!-- SECTION:NOTES:END -->
