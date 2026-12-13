---
id: TASK-0388
title: 'CMT: Cut comments in checks, core and notify crates'
status: Done
assignee: []
created_date: '2026-12-13 16:33'
updated_date: '2026-12-13 16:48'
labels:
  - comments
  - cleanup
dependencies: []
parent_task_id: 'TASK-0391'
modified_files:
  - crates/checks/src/container.rs
  - crates/checks/src/dns.rs
  - crates/checks/src/docker.rs
  - crates/checks/src/endpoint.rs
  - crates/checks/src/http.rs
  - crates/checks/src/lib.rs
  - crates/checks/src/mqtt.rs
  - crates/checks/src/ping.rs
  - crates/checks/src/quote.rs
  - crates/checks/src/redis.rs
  - crates/checks/src/smtp.rs
  - crates/checks/src/snmp.rs
  - crates/checks/src/sql.rs
  - crates/checks/src/tcp.rs
  - crates/checks/src/tls.rs
  - crates/checks/src/websocket.rs
  - crates/core/src/assert.rs
  - crates/core/src/assertion.rs
  - crates/core/src/check.rs
  - crates/core/src/check/database.rs
  - crates/core/src/check/docker.rs
  - crates/core/src/check/http.rs
  - crates/core/src/check/mqtt.rs
  - crates/core/src/check/push.rs
  - crates/core/src/check/redact.rs
  - crates/core/src/check/smtp.rs
  - crates/core/src/check/snmp.rs
  - crates/core/src/check/websocket.rs
  - crates/core/src/event.rs
  - crates/core/src/health.rs
  - crates/core/src/interval.rs
  - crates/core/src/lib.rs
  - crates/core/src/monitor.rs
  - crates/core/src/parse.rs
  - crates/core/src/rollup.rs
  - crates/core/src/rule.rs
  - crates/core/src/step.rs
  - crates/notify/src/alert.rs
  - crates/notify/src/alertmanager.rs
  - crates/notify/src/dispatch.rs
  - crates/notify/src/dispatch/clock.rs
  - crates/notify/src/dispatch/fake.rs
  - crates/notify/src/dispatch/handle.rs
  - crates/notify/src/dispatch/store.rs
  - crates/notify/src/dispatch/tests.rs
  - crates/notify/src/email.rs
  - crates/notify/src/email/tests.rs
  - crates/notify/src/error.rs
  - crates/notify/src/group.rs
  - crates/notify/src/http.rs
  - crates/notify/src/lib.rs
  - crates/notify/src/maintenance.rs
  - crates/notify/src/matcher.rs
  - crates/notify/src/receiver.rs
  - crates/notify/src/route.rs
  - crates/notify/src/secret.rs
  - crates/notify/src/template.rs
  - crates/notify/src/test_log.rs
  - crates/notify/src/test_support.rs
  - crates/notify/src/webhook.rs
priority: low
ordinal: 1000
dedup_key: 'comments:checks-core-notify'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**Comment lines**: 2846 of 19442 (14.6%) across 60 files, at 1d979cd

| File | Comment lines | Total |
|------|---------------|-------|
| `crates/checks/src/container.rs` | 16 | 90 |
| `crates/checks/src/dns.rs` | 47 | 413 |
| `crates/checks/src/docker.rs` | 35 | 404 |
| `crates/checks/src/endpoint.rs` | 25 | 194 |
| `crates/checks/src/http.rs` | 71 | 699 |
| `crates/checks/src/lib.rs` | 38 | 153 |
| `crates/checks/src/mqtt.rs` | 71 | 780 |
| `crates/checks/src/ping.rs` | 61 | 372 |
| `crates/checks/src/quote.rs` | 9 | 55 |
| `crates/checks/src/redis.rs` | 39 | 432 |
| `crates/checks/src/smtp.rs` | 59 | 726 |
| `crates/checks/src/snmp.rs` | 78 | 751 |
| `crates/checks/src/sql.rs` | 47 | 295 |
| `crates/checks/src/tcp.rs` | 15 | 103 |
| `crates/checks/src/tls.rs` | 39 | 256 |
| `crates/checks/src/websocket.rs` | 37 | 474 |
| `crates/core/src/assert.rs` | 80 | 546 |
| `crates/core/src/assertion.rs` | 53 | 365 |
| `crates/core/src/check.rs` | 93 | 526 |
| `crates/core/src/check/database.rs` | 57 | 309 |
| `crates/core/src/check/docker.rs` | 40 | 279 |
| `crates/core/src/check/http.rs` | 53 | 234 |
| `crates/core/src/check/mqtt.rs` | 57 | 278 |
| `crates/core/src/check/push.rs` | 31 | 175 |
| `crates/core/src/check/redact.rs` | 76 | 386 |
| `crates/core/src/check/smtp.rs` | 41 | 202 |
| `crates/core/src/check/snmp.rs` | 32 | 209 |
| `crates/core/src/check/websocket.rs` | 43 | 203 |
| `crates/core/src/event.rs` | 12 | 60 |
| `crates/core/src/health.rs` | 21 | 60 |
| `crates/core/src/interval.rs` | 19 | 134 |
| `crates/core/src/lib.rs` | 8 | 42 |
| `crates/core/src/monitor.rs` | 82 | 710 |
| `crates/core/src/parse.rs` | 7 | 49 |
| `crates/core/src/rollup.rs` | 60 | 394 |
| `crates/core/src/rule.rs` | 5 | 23 |
| `crates/core/src/step.rs` | 35 | 280 |
| `crates/notify/src/alert.rs` | 71 | 412 |
| `crates/notify/src/alertmanager.rs` | 36 | 276 |
| `crates/notify/src/dispatch.rs` | 115 | 493 |
| `crates/notify/src/dispatch/clock.rs` | 20 | 67 |
| `crates/notify/src/dispatch/fake.rs` | 11 | 75 |
| `crates/notify/src/dispatch/handle.rs` | 41 | 93 |
| `crates/notify/src/dispatch/store.rs` | 45 | 136 |
| `crates/notify/src/dispatch/tests.rs` | 91 | 1100 |
| `crates/notify/src/email.rs` | 77 | 339 |
| `crates/notify/src/email/tests.rs` | 27 | 367 |
| `crates/notify/src/error.rs` | 24 | 99 |
| `crates/notify/src/group.rs` | 95 | 495 |
| `crates/notify/src/http.rs` | 61 | 365 |
| `crates/notify/src/lib.rs` | 42 | 233 |
| `crates/notify/src/maintenance.rs` | 107 | 675 |
| `crates/notify/src/matcher.rs` | 59 | 336 |
| `crates/notify/src/receiver.rs` | 80 | 524 |
| `crates/notify/src/route.rs` | 114 | 645 |
| `crates/notify/src/secret.rs` | 15 | 67 |
| `crates/notify/src/template.rs` | 60 | 453 |
| `crates/notify/src/test_log.rs` | 26 | 106 |
| `crates/notify/src/test_support.rs` | 6 | 32 |
| `crates/notify/src/webhook.rs` | 31 | 393 |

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
