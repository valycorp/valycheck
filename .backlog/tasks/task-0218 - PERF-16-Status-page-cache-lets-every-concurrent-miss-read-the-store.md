---
id: TASK-0218
title: 'PERF-16: Status page cache lets every concurrent miss read the store'
status: To Do
assignee: []
created_date: '2026-12-04 23:48'
updated_date: '2026-12-05 10:16'
labels:
  - code-review-rust
  - perf
dependencies: []
parent_task_id: 'TASK-0227'
modified_files:
  - crates/web/src/status.rs
priority: medium
ordinal: 1000
dedup_key: 'PERF-16:crates/web/src/status.rs:status_page'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/web/src/status.rs:200-219 (status_page: fresh() at 205, entries() at 208, keep() at 211), crates/web/src/status.rs:32-35 (ENTRIES_TTL doc)`

**What**: `status_page` checks `status_cache.fresh(...)`, and on a miss awaits `entries(&state.store, page, ...)` and only then calls `keep`. Nothing marks a load as in flight, so every request that arrives while the entry is absent or expired runs the full read itself: `store.monitors()` plus `state`, `latest_beats` and `rollups` for each selected monitor (`list::per_monitor`). The `ENTRIES_TTL` doc states the cache "bounds the queries anonymous clients can cause to one read per page per period", which holds only for sequential requests.

**Why it matters**: `/status/{slug}` is unauthenticated. A burst of N parallel requests at each 10 s expiry causes N full reads (each 1 + 3·monitors queries), fanned out four at a time against SQLite's ten-connection pool that the scheduler's writes share. PERF-16 calls out the missing answer for concurrent misses (stampede) as the finding; here it also falsifies the documented bound (SEC-33).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Concurrent requests for one slug with a stale or missing entry cause one store read; the others wait for it or are served the previous entries
- [ ] #2 A test sends several concurrent requests for an expired slug and asserts the store was read once (for example via a counting wrapper or by observing identical `Arc<[Entry]>` instances)
- [ ] #3 The `ENTRIES_TTL` doc comment matches the behaviour that ships
<!-- AC:END -->
