---
id: TASK-0293
title: 'DUP-3: The internal-error page mapping is copied into six modules and the timestamp formatter into four'
status: Done
assignee: []
created_date: '2026-12-05 20:20'
updated_date: '2026-12-06 09:47'
labels:
  - code-review-rust
  - duplication
dependencies: []
parent_task_id: 'TASK-0308'
modified_files:
  - crates/web/src/views/mod.rs
  - crates/web/src/alerts.rs
  - crates/web/src/detail.rs
  - crates/web/src/list.rs
  - crates/web/src/manage.rs
  - crates/web/src/maintenance.rs
  - crates/web/src/tokens.rs
  - crates/web/src/auth.rs
  - crates/web/src/views/alerts.rs
  - crates/web/src/views/monitor_detail.rs
  - crates/web/src/views/maintenance.rs
  - crates/web/src/views/tokens.rs
priority: low
ordinal: 1000
dedup_key: 'DUP-3:crates/web/src/views/mod.rs:error_page'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/web/src/views/mod.rs:38` (`error_page`, the natural home), with the copies at `crates/web/src/alerts.rs:119`, `crates/web/src/detail.rs:119`, `crates/web/src/list.rs:79`, `crates/web/src/manage.rs:82`, `crates/web/src/maintenance.rs:108`, `crates/web/src/tokens.rs:174`, `crates/web/src/auth.rs:222`, and `crates/web/src/views/alerts.rs:231`, `crates/web/src/views/monitor_detail.rs:248`, `crates/web/src/views/maintenance.rs:172`, `crates/web/src/views/tokens.rs:131`

**What**: two patterns are repeated module by module.

1. Mapping a store failure to the 500 page. Six modules declare their own `fn internal` (`alerts.rs:119`, `detail.rs:119`, `manage.rs:82`, `maintenance.rs:108`, `tokens.rs:174`, `auth.rs:222`), `list.rs:79` inlines the same four lines, and `badge.rs:63`, `api.rs:97`, `metrics.rs:386`, `metrics.rs:402`, `status.rs:240` each hand-roll a variant of it. The sentence "Something went wrong on our side." is written out seven times (`maintenance.rs:110`, `tokens.rs:176`, `list.rs:83`, `alerts.rs:121`, `auth.rs:213`, `manage.rs:68`, `detail.rs:121`). They agree today because they were written together; each new handler adds another copy.
2. `format_time(at: Timestamp) -> String`, which is `at.strftime(..).to_string()` over one of two formats: `%Y-%m-%d %H:%M:%S UTC` (`views/monitor_detail.rs:248`, `views/alerts.rs:231`) and `%Y-%m-%d %H:%M UTC` (`views/maintenance.rs:172`, `views/tokens.rs:131`).

Smaller copies of the same kind: the htmx-request test is `auth::is_htmx` (`auth.rs:154`) and again inline at `manage.rs:109`, where `manage::redirect` (`manage.rs:108`) repeats `auth::to_login` (`auth.rs:183`) with another status and target; `status.canonical_reason().unwrap_or("Error")` is at `badge.rs:68`, `views/mod.rs:39` and `views/status.rs:162`.

**Why it matters**: one error-mapping function is the difference between "a store failure is logged once, at the handling site, with the same message" being a property of the crate and being a convention each module has to remember. The six `internal`s already differ in what they log ("cannot render an alerting page", "cannot show a monitor", "monitor management failed", "maintenance page failed", "tokens page failed", "auth request failed"); a shared helper that takes that context would keep the difference without the copy.

**Fix direction**: one `views::internal(context: &str, cause: impl Display) -> (StatusCode, Markup)` that logs and returns the 500 page, used through `map_err`; one or two named time formatters in `views` (for example `format_time` and `format_minute`). Whether the remaining small copies are folded in is the implementor's call (DUP-9).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 One function maps an internal failure to the 500 error page and logs its cause; no module declares its own, and the sentence it shows is written once.
- [x] #2 The log line still names the handler that failed (one context string per call site), and each failure is logged exactly once, where it is handled.
- [x] #3 Timestamps are formatted by helpers defined once in the views; the per-module format_time functions are gone.
- [x] #4 Rendered output does not change: the existing page, snapshot and error-page tests pass unchanged.

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
One `views::internal(context, cause)` logs the cause and returns the 500 page; the sentence is written once (views/mod.rs). alerts, detail, list, maintenance and tokens call it with a context per call site. auth.rs and manage.rs keep a one-line `internal` adapter that wraps `views::internal` into their own `Failure` enum (for `map_err` over many call sites); it neither logs nor builds a page itself. `Failure` lost `PartialEq`, so the manage unit test of `store_failed` now asserts the 500 status instead of comparing variants; no page, snapshot or error-page test changed. Time formatting: `views::format_time` (seconds) and `views::format_minute`, the per-module copies and charts' `format_start` removed. badge/api/metrics/status were outside this wave's file scope and were left as they are.
<!-- SECTION:NOTES:END -->
