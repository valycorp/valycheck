---
id: TASK-0031
title: 'web: monitor list with live status over SSE'
status: Done
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-29 12:23'
labels:
  - phase-2
  - web
  - ui
dependencies:
  - TASK-0029
  - TASK-0028
  - TASK-0023
parent_task_id: 'TASK-0003'
modified_files:
  - crates/web/src/views/monitors.rs
  - crates/web/src/sse.rs
priority: high
ordinal: 1000
dedup_key: 'plan-p2-list'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
List page grouped by labels, status pill, last latency, uptime 24h. axum `Sse` endpoint subscribing to the scheduler broadcast; htmx SSE extension swaps per-monitor rows. Handle lagged broadcast receivers (resend snapshot).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Handler test for list HTML
- [x] #2 SSE test: a published beat arrives as an event; lagged receiver recovers

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
From TASK-0028: "/" is behind the admin guard but not routed yet (login redirects to "/"). Logout is POST /logout (hx-post or a plain form; both pass CSRF); add a logout button to the nav, which views::layout does not have yet.

Done on feat/monitor-list. The scheduler's Event enum moved to valycheck_core::Event (core/src/event.rs, with Event::monitor()); src/scheduler.rs re-exports it, so scheduler::Event still works. AppState gained one field, events: broadcast::Sender<valycheck_core::Event>, set with AppState::with_events (default: a broadcast nobody publishes to). GET / (crates/web/src/list.rs) lists monitors grouped by their full label set (unlabelled last, rows by name), with status pill, last latency (latest beat), 24h uptime merged from minutely rollups and 24 hourly uptime bars (charts::uptime_bars). GET /monitors/events (crates/web/src/sse.rs) streams one SSE event per State/Beat about a stored monitor, named monitor-<hex of id>, data = the re-rendered <tr>, which swaps itself (sse-swap, hx-swap=outerHTML); Transition events are skipped. A lagged receiver resubscribes (dropping the stale backlog) and resends every row from the store. htmx-ext-sse 2.2.4 vendored as assets/htmx-ext-sse.min.js (README + checksum test) and loaded by the layout on every page. The nav has a Log out button (plain POST form, passes CSRF by Origin); it shows on the login page too, since page() has no session flag. New deps: futures-util (already in the tree via axum) for stream::unfold, tracing in web for logging store errors. Uptime/bars lag by the rollup delay (minutes rolled up once 5 min old).
From TASK-0033: link each monitor row to /monitors/{id}/edit and add a 'New monitor' link to /monitors/new; views::monitor_form::monitor_path(id) percent-encodes the id (file monitor ids are names). Delete redirects to /.

<!-- SECTION:NOTES:END -->
