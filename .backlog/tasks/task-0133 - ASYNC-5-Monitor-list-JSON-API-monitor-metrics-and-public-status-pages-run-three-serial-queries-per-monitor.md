---
id: TASK-0133
title: 'ASYNC-5: Monitor list, JSON API, monitor metrics and public status pages run three serial queries per monitor'
status: Done
assignee: []
created_date: '2026-12-01 19:50'
updated_date: '2026-12-01 22:32'
labels:
  - code-review-rust
  - idioms
dependencies: []
parent_task_id: 'TASK-0162'
modified_files:
  - crates/web/src/list.rs
  - crates/web/src/api.rs
  - crates/web/src/metrics.rs
  - crates/web/src/status.rs
priority: medium
ordinal: 1000
dedup_key: 'ASYNC-5:crates/web/src/list.rs:rows'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/web/src/list.rs:98-105` (`rows`, via `Status::stored` :90-94 and `row` :108-118), `crates/web/src/api.rs:248-255` (`monitors`, via `monitor_body` :228-233), `crates/web/src/metrics.rs:372-380` (`load`), `crates/web/src/status.rs:147-163` (`entries`)

**What**: Each of these loops over `store.monitors()` and awaits `store.state`, `store.latest_beats(.., 1)` and (all but metrics) `store.rollups(.., ChartRange::Day, ..)` for one monitor before starting the next: 2N+1 or 3N+1 sequential round-trips per page view, scrape or API call. The per-monitor reads are independent of each other. `list::rows` also runs again for every SSE subscriber that lags (`sse.rs:134`). `status::entries` is reachable without login and has no cache, and it loads state and rollups for every monitor on the page on each request. The "merge a day of rollups" loop is also written three times (`api.rs:230-233`, `badge.rs:103-106`, `list.rs:115-118`).

**Why it matters**: Latency grows linearly with the monitor count on the hottest read paths, and `/status/{slug}` gives an anonymous client a cheap way to make the server issue hundreds of queries per request against the same database the scheduler writes to.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 The four call sites read health, latest beat and day rollups for all monitors in a bounded number of queries (batched store methods) or with a bounded concurrent fan-out, not one monitor at a time
- [x] #2 `/status/{slug}` filters by the page's matchers before loading per-monitor data (already true) and its result is cached for a short named TTL or otherwise bounded per request
- [x] #3 The day-rollup merge exists once and is shared by api, badge and list

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.06; parent link cleared at triage so the finding can join a wave.

list::per_monitor runs per-monitor reads as a bounded fan-out (READ_FANOUT = 4, ordered via buffered) for list::rows, api::monitors, metrics::load and status::entries. Status pages filter by matchers first and cache their entries per slug for ENTRIES_TTL = 10s (status::EntriesCache in AppState). list::merged is the one rollup merge, used by list, api and badge.

<!-- SECTION:NOTES:END -->
