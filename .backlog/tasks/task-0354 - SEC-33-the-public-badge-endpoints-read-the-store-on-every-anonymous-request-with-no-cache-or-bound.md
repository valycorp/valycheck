---
id: TASK-0354
title: 'SEC-33: the public badge endpoints read the store on every anonymous request, with no cache or bound'
status: To Do
assignee: []
created_date: '2026-12-12 17:31'
updated_date: '2026-12-12 17:47'
labels:
  - code-review-rust
  - security
dependencies: []
parent_task_id: 'TASK-0364'
modified_files:
  - crates/web/src/badge.rs
priority: medium
ordinal: 1000
dedup_key: 'SEC-33:crates/web/src/badge.rs:routes'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/web/src/badge.rs:107` (`status`), `crates/web/src/badge.rs:122` (`uptime`), `crates/web/src/badge.rs:140` (`response`)

**What**: `/badge/*` is public (`auth::is_public`). Every request runs `store.monitor(id)` and then `store.state` or `store.rollups`: `response.svg` and `uptime/24h.svg` read and merge a day of minutely buckets (up to 1440 rows), `uptime/1y.svg` a year of daily ones. A request for an unknown or private id still costs the monitor lookup. The only limit is `Cache-Control: max-age=60`, which a client is free to ignore. The public status pages in the same crate were given `EntriesCache` for this reason: "The page is public, so this bounds the queries anonymous clients can cause to one read per page per period" (`status.rs:37`).

**Why it matters**: Badges are made to be embedded on public pages, so the endpoint is reachable by anyone and cheap to hammer. Each request takes a connection from the store's pool of ten, which the scheduler's writes share (`list.rs:30` keeps page reads to four for that reason). Anonymous load on badges competes with storing beats. SEC-33: bound the resources untrusted input can consume.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 A badge for one (monitor, kind, range) is read from the store at most once per stated period, however many anonymous requests arrive; concurrent misses share one read
- [ ] #2 The cache has a stated key, value, maximum size and TTL (PERF-16); unknown ids cannot grow it without bound
- [ ] #3 A test shows repeated requests for one badge within the period cause one store read
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0327.06; parent link cleared at triage so the wave can own it.
<!-- SECTION:NOTES:END -->
