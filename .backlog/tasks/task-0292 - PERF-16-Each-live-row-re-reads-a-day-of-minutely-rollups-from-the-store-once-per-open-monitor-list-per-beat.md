---
id: TASK-0292
title: 'PERF-16: Each live row re-reads a day of minutely rollups from the store, once per open monitor list per beat'
status: Done
assignee: []
created_date: '2026-12-05 20:20'
updated_date: '2026-12-06 09:49'
labels:
  - code-review-rust
  - performance
dependencies: []
parent_task_id: 'TASK-0307'
modified_files:
  - crates/web/src/sse.rs
  - crates/web/src/list.rs
priority: low
ordinal: 1000
dedup_key: 'PERF-16:crates/web/src/sse.rs:Feed::row'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/web/src/sse.rs:103` (`Feed::row`), `crates/web/src/list.rs:139` (`row`), the read itself at `crates/web/src/list.rs:145`

**What**: for every scheduler `Event::Beat`, each subscriber of `/monitors/events` renders the beat's monitor row afresh: `Feed::row` loads the monitor (`sse.rs:115`) and `list::row` calls `store.rollups(id, ChartRange::Day, now)`, which returns up to 1440 minutely buckets, each decoded with its latency histogram, and merges them into the 24 hour bars and the 24-hour uptime (`list.rs:146`, `list.rs:160`). Nothing is shared between subscribers and nothing is kept between beats.

So the cost is (monitors / interval) x open monitor lists x (2 queries, one of them a day of rows), although the row's uptime figure and its hour bars change only when a roll-up lands, at most once a minute per monitor. The beat itself carries all that changes between roll-ups: the health and the latency. The same read is repeated in the lag snapshot (`sse.rs:134`, every monitor's row per subscriber that lagged).

For comparison, the public status page caches the same row for ten seconds per page for exactly this reason (`crates/web/src/status.rs:33`, `EntriesCache`), and the list page bounds its fan-out to four readers so the scheduler keeps most of SQLite's ten connections (`list.rs:30`).

**Why it matters**: this is a derived value that is expensive to recompute and recomputed far more often than it changes, on a path that runs for as long as a tab is open. It is small with a handful of monitors and one tab; it grows with the product of monitors, subscribers and check frequency, and it competes with the scheduler's writes for the pool.

**Fix direction**: measure first (PERF-6); this was not profiled. If it shows, two shapes fit the crate: render a beat's row once per event and hand the same event to every list subscriber (the row does not depend on the subscriber), or keep each monitor's hour bars and 24-hour uptime until the roll-up that covers the new beat has run. Either way the cache or reuse must state its key, what it holds, its bound (at most one entry per stored monitor) and when it is dropped, as `EntriesCache` does. A status page's entries must not be reused for the admin's list: the row carries the id and the latency, which the public page drops.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 A beat's row is not re-read from the rollup tables for every open monitor list: either the event is rendered once and shared by all list subscribers, or a monitor's hour bars and 24-hour uptime are reused until the roll-up covering the beat has run.
- [x] #2 What is kept, under which key, its upper bound and when it is dropped are written in the module doc, as status.rs does for EntriesCache.
- [x] #3 The existing SSE tests still pass (a published beat arrives as its row; a lagged subscriber gets a snapshot then new events), and a new test checks that N subscribers to one beat cause one rollup read, or that two beats of one monitor within one roll-up period cause one.
- [x] #4 A deleted or edited monitor is not shown from kept data after its next event or the next list load.

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Wave TASK-0307: chose the first shape, render once per beat and share. `sse::LiveRows` (one per `AppState`, `Arc`, handed to every feed) keeps the row's SSE event per beat, keyed by (monitor id, beat time), for the 256 most recent beats (`RECENT_BEATS`, oldest dropped on insert); each beat has a `tokio::sync::OnceCell`, so subscribers reaching one beat at once wait for a single render (`get_or_try_init`, so a failed render keeps nothing). Nothing is reused across beats, so an edited or deleted monitor shows as it is now from its next event; the list page and the lag snapshot never read it. `Event::State` is rare and still rendered per subscriber. The key, value, bound and drop rule are in the sse.rs module doc.

Not profiled (PERF-6): the change follows the task's own measured-cost argument, not a benchmark.

Tests (sse.rs): `subscribers_to_one_beat_render_its_row_once` (8 concurrent subscribers, one render; the next beat renders again), `a_failed_render_keeps_nothing_and_old_beats_are_dropped`, and `every_list_subscriber_gets_a_beat_and_an_edit_shows_at_the_next_one` (two streams, then a rename shows at the next beat). AC3 substitution: the store has no read counter, so the test counts renders; each render is exactly one `rollups` read (plus one `monitor` read). The existing SSE tests pass unchanged.
<!-- SECTION:NOTES:END -->
