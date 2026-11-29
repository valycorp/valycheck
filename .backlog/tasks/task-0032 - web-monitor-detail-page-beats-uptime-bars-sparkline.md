---
id: TASK-0032
title: 'web: monitor detail page (beats, uptime bars, sparkline)'
status: Done
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-29 13:03'
labels:
  - phase-2
  - web
  - ui
dependencies:
  - TASK-0029
  - TASK-0028
  - TASK-0030
  - TASK-0021
parent_task_id: 'TASK-0003'
modified_files:
  - crates/web/src/views/monitor_detail.rs
priority: high
ordinal: 1000
dedup_key: 'plan-p2-detail'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Detail page: current health, recent beats table (paginated), uptime bars + sparkline for 24h/7d/30d from rollups, cert expiry for HTTP. Live updates via the same SSE stream.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Handler tests for detail with fixture data
- [x] #2 Range switch uses rollup queries only

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
From TASK-0030: render charts with valycheck_web::views::charts::{uptime_bars, sparkline}(&[Bucket]); pass one Bucket { start, rollup } per span with gaps filled by Rollup::default(). Marks carry classes (bar-up, bar-degraded, bar-down, bar-maintenance, bar-none, spark-line, spark-dot) for dark-mode CSS overrides; fills default to the app.css light colours.

From TASK-0031 (feat/monitor-list): list rows (views::monitors::row) show the name as plain text; link it to the detail page once its route exists.

Done on feat/monitor-detail. crates/web/src/detail.rs (routes, store reads, live events) + views/monitor_detail.rs (maud). GET /monitors/{id}?range=24h|7d|30d&page=N renders the page; GET /monitors/{id}/charts?range=… and /monitors/{id}/beats?page=… are the fragments htmx swaps (hx-get + hx-target, with plain href fallbacks to the full page; unknown range/page values fall back to 24h/page 1). Charts read Store::rollups only and are bucketed into fixed bars with gaps filled by Rollup::default(): 24h = 96 x 15 min (minutely), 7d = 84 x 2 h (hourly), 30d = 90 x 8 h (hourly); list::hours now calls a shared list::spans(buckets, now, width_s, count). The charts block also shows uptime, mean and p95 latency over the range. Status block: health pill, last check time, latest latency, and for HTTP monitors the certificate expiry (from the latest beat's cert_expires_at, with whole days left). Live updates: the page connects to the existing stream as /monitors/events?monitor=<percent-encoded id>; that view sends a `status` event (status block, swapped innerHTML) on Beat/State and a `beat` event (a <tr> prepended to the first page's tbody) on Beat; other monitors and transitions send nothing; a lagged subscriber gets the status afresh (missed beats show on reload). Beats pagination: 25 per page via latest_beats(page*25+1) and skipping in memory, since store changes were out of scope; pages are capped at 400 (10 000 beats). A keyset query (beats before a timestamp) in the store would lift that. List rows now link the name to the detail page (monitor_path); the detail page links to /edit. No binary wiring needed: routes are in web::router and the stream uses AppState.events.

<!-- SECTION:NOTES:END -->
