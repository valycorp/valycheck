---
id: TASK-0389
title: 'CMT: Cut comments in store and web crates'
status: Done
assignee: []
created_date: '2026-12-13 16:33'
updated_date: '2026-12-13 16:48'
labels:
  - comments
  - cleanup
dependencies: []
parent_task_id: 'TASK-0392'
modified_files:
  - crates/store/src/admin.rs
  - crates/store/src/alerts.rs
  - crates/store/src/backup.rs
  - crates/store/src/beats.rs
  - crates/store/src/codec.rs
  - crates/store/src/database.rs
  - crates/store/src/error.rs
  - crates/store/src/lib.rs
  - crates/store/src/maintenance.rs
  - crates/store/src/monitors.rs
  - crates/store/src/rollup.rs
  - crates/store/src/rollup/steps.rs
  - crates/store/src/sessions.rs
  - crates/store/src/test_support.rs
  - crates/store/src/tokens.rs
  - crates/store/src/totp.rs
  - crates/web/assets/theme.js
  - crates/web/src/alerts.rs
  - crates/web/src/alerts/tests.rs
  - crates/web/src/api.rs
  - crates/web/src/api/tests.rs
  - crates/web/src/assets.rs
  - crates/web/src/auth.rs
  - crates/web/src/auth/limiter.rs
  - crates/web/src/auth/second_factor.rs
  - crates/web/src/auth/tests.rs
  - crates/web/src/auth/tests/totp.rs
  - crates/web/src/auth/totp.rs
  - crates/web/src/badge.rs
  - crates/web/src/base_url.rs
  - crates/web/src/control.rs
  - crates/web/src/detail.rs
  - crates/web/src/detail/tests.rs
  - crates/web/src/lib.rs
  - crates/web/src/list.rs
  - crates/web/src/maintenance.rs
  - crates/web/src/manage.rs
  - crates/web/src/manage/form.rs
  - crates/web/src/manage/tests.rs
  - crates/web/src/metrics.rs
  - crates/web/src/metrics/tests.rs
  - crates/web/src/push.rs
  - crates/web/src/sse.rs
  - crates/web/src/status.rs
  - crates/web/src/tokens.rs
  - crates/web/src/tokens/tests.rs
  - crates/web/src/views/account.rs
  - crates/web/src/views/alerts.rs
  - crates/web/src/views/auth.rs
  - crates/web/src/views/badge.rs
  - crates/web/src/views/charts.rs
  - crates/web/src/views/layout.rs
  - crates/web/src/views/maintenance.rs
  - crates/web/src/views/mod.rs
  - crates/web/src/views/monitor_detail.rs
  - crates/web/src/views/monitor_form.rs
  - crates/web/src/views/monitors.rs
  - crates/web/src/views/status.rs
  - crates/web/src/views/tokens.rs
priority: low
ordinal: 1000
dedup_key: 'comments:store-web'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**Comment lines**: 2834 of 20736 (13.7%) across 59 files, at 1d979cd

| File | Comment lines | Total |
|------|---------------|-------|
| `crates/store/src/admin.rs` | 31 | 229 |
| `crates/store/src/alerts.rs` | 93 | 501 |
| `crates/store/src/backup.rs` | 54 | 341 |
| `crates/store/src/beats.rs` | 43 | 318 |
| `crates/store/src/codec.rs` | 32 | 203 |
| `crates/store/src/database.rs` | 62 | 369 |
| `crates/store/src/error.rs` | 58 | 238 |
| `crates/store/src/lib.rs` | 133 | 664 |
| `crates/store/src/maintenance.rs` | 26 | 170 |
| `crates/store/src/monitors.rs` | 111 | 694 |
| `crates/store/src/rollup.rs` | 131 | 857 |
| `crates/store/src/rollup/steps.rs` | 41 | 311 |
| `crates/store/src/sessions.rs` | 10 | 88 |
| `crates/store/src/test_support.rs` | 45 | 270 |
| `crates/store/src/tokens.rs` | 71 | 414 |
| `crates/store/src/totp.rs` | 97 | 439 |
| `crates/web/assets/theme.js` | 8 | 39 |
| `crates/web/src/alerts.rs` | 53 | 250 |
| `crates/web/src/alerts/tests.rs` | 4 | 294 |
| `crates/web/src/api.rs` | 39 | 298 |
| `crates/web/src/api/tests.rs` | 10 | 246 |
| `crates/web/src/assets.rs` | 33 | 245 |
| `crates/web/src/auth.rs` | 143 | 603 |
| `crates/web/src/auth/limiter.rs` | 39 | 230 |
| `crates/web/src/auth/second_factor.rs` | 58 | 325 |
| `crates/web/src/auth/tests.rs` | 32 | 599 |
| `crates/web/src/auth/tests/totp.rs` | 16 | 293 |
| `crates/web/src/auth/totp.rs` | 37 | 256 |
| `crates/web/src/badge.rs` | 69 | 448 |
| `crates/web/src/base_url.rs` | 13 | 119 |
| `crates/web/src/control.rs` | 31 | 60 |
| `crates/web/src/detail.rs` | 37 | 279 |
| `crates/web/src/detail/tests.rs` | 11 | 217 |
| `crates/web/src/lib.rs` | 131 | 621 |
| `crates/web/src/list.rs` | 40 | 417 |
| `crates/web/src/maintenance.rs` | 37 | 307 |
| `crates/web/src/manage.rs` | 66 | 387 |
| `crates/web/src/manage/form.rs` | 93 | 1198 |
| `crates/web/src/manage/tests.rs` | 26 | 664 |
| `crates/web/src/metrics.rs` | 88 | 535 |
| `crates/web/src/metrics/tests.rs` | 6 | 284 |
| `crates/web/src/push.rs` | 30 | 223 |
| `crates/web/src/sse.rs` | 92 | 549 |
| `crates/web/src/status.rs` | 99 | 644 |
| `crates/web/src/tokens.rs` | 71 | 314 |
| `crates/web/src/tokens/tests.rs` | 5 | 224 |
| `crates/web/src/views/account.rs` | 16 | 178 |
| `crates/web/src/views/alerts.rs` | 27 | 262 |
| `crates/web/src/views/auth.rs` | 6 | 85 |
| `crates/web/src/views/badge.rs` | 28 | 211 |
| `crates/web/src/views/charts.rs` | 55 | 410 |
| `crates/web/src/views/layout.rs` | 39 | 224 |
| `crates/web/src/views/maintenance.rs` | 7 | 188 |
| `crates/web/src/views/mod.rs` | 17 | 126 |
| `crates/web/src/views/monitor_detail.rs` | 33 | 274 |
| `crates/web/src/views/monitor_form.rs` | 38 | 541 |
| `crates/web/src/views/monitors.rs` | 77 | 560 |
| `crates/web/src/views/status.rs` | 30 | 274 |
| `crates/web/src/views/tokens.rs` | 6 | 129 |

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
Comment lines 2834 -> 1249 (56% cut) across the 59 files; comments.py check-diff ok; ops verify passed pre-merge and on integration. crates/web/src/tokens/tests.rs left unchanged (5 lines, each explains test setup). Four field docs kept in crates/store/src/error.rs so rustfmt keeps the variant layout.
<!-- SECTION:NOTES:END -->
