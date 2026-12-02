---
id: TASK-0189
title: 'ASYNC-4: latest_alerts issues one sequential query per fingerprint'
status: Done
assignee: []
created_date: '2026-12-02 21:45'
updated_date: '2026-12-02 22:30'
labels:
  - code-review-rust
  - async
dependencies: []
parent_task_id: 'TASK-0191'
modified_files:
  - crates/store/src/alerts.rs
priority: low
ordinal: 1000
dedup_key: 'ASYNC-4:crates/store/src/alerts.rs:Store::latest_alerts'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/store/src/alerts.rs:162-179` (`Store::latest_alerts`)

**What**: For each fingerprint in the slice, the loop awaits a separate `SELECT ... WHERE fingerprint = $1 ORDER BY started_at DESC, id DESC LIMIT 1`, so N fingerprints cost N database round trips one after another. The caller is the alert dispatcher (`src/app/alerting.rs:170`), with one fingerprint per alert in a group.

**Why it matters**: ASYNC-4 prefers one batched query over a row-at-a-time loop. A large alert group, for example many monitors down at once in an outage, means many sequential pool acquisitions on the alerting path, and on Postgres a network round trip each, exactly when notifications need to go out quickly. One query (`WHERE fingerprint IN (...)` with a window function or `max(started_at)` per fingerprint, built with `QueryBuilder`) does it in one round trip. Low because typical groups are small.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 latest_alerts fetches all requested fingerprints in a bounded number of queries (one, or one per fixed-size chunk), independent of the slice length
- [x] #2 The result order still matches the input order and fingerprints with no episode are still omitted; the existing alert tests pass on both backends

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
latest_alerts now runs one QueryBuilder query per chunk of 500 fingerprints ((fingerprint, started_at) IN (SELECT fingerprint, max(started_at) ... GROUP BY fingerprint)), then reorders to the input order. New test latest_alerts_follow_the_order_given. ops verify, ops test, ops qa (incl. Postgres) pass.
<!-- SECTION:NOTES:END -->
