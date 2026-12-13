---
id: TASK-0359
title: 'CL-3: one stored beat or bucket that does not decode stops every later rollup, and with it the pruning of beats, with no way past the row'
status: Done
assignee: []
created_date: '2026-12-12 17:32'
updated_date: '2026-12-12 23:38'
labels:
  - code-review-rust
  - cognitive-load
dependencies: []
parent_task_id: 'TASK-0363'
modified_files:
  - crates/store/src/rollup/steps.rs
  - crates/store/src/rollup.rs
priority: low
ordinal: 1000
dedup_key: 'CL-3:crates/store/src/rollup/steps.rs:roll_level'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/store/src/rollup/steps.rs:97-131` (`rollups_of_beats`, `rollups_of_rollups`), `:164-205` (`roll_level`), `:218-227` (the prune cutoffs); `crates/store/src/rollup.rs:210-225` (`decode_rollup`)

**What**: `rollups_of_beats` and `rollups_of_rollups` decode every row of the chunk with `?`. A row that does not decode fails the chunk's transaction before `set_watermark`, so the next run starts at the same window, reads the same row and fails again, at every interval, for every monitor. What can break a row that the schema's checks let through: a beat whose `at` or `cert_expires_at` is outside jiff's `Timestamp` range (no check bounds them), a bucket whose `latency` array is not exactly the histogram's bucket count (the check only says it is an array; `counts.try_into()` in `decode_rollup` needs the exact length, so a release that changes `LatencyHistogram`'s buckets, or a downgrade across one, makes every stored bucket fail), or a count above `u32::MAX`. Rows written by hand or restored from another version are the same cases `Store::monitors` was taught to skip in TASK-0232.

The stall also stops retention: `prune` deletes beats before `min(now - retention, minutely watermark)`, and the watermark no longer moves, so every beat after the bad minute is kept for good and `beats` grows without bound. Charts stop gaining buckets at the same point. The only sign is `rollup failed` in the log each interval; the error names the row, but nothing short of editing the database gets the job past it.

**Why it matters**: a single bad row turns into a permanent, system-wide loss of rollups and an unbounded table, in a job whose docs promise only that the call errors "when a stored beat or bucket no longer decodes". The rollup assumes every stored row decodes, and nothing enforces that at the schema or handles it in the job.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 A beat or source bucket that does not decode no longer stops the level: the job logs it with its row key, leaves it out of the bucket it would have counted into, and advances the watermark past it (or the schema gains the checks that make such a row impossible, with both migration sets)
- [x] #2 A query failure still fails the run without advancing the watermark, as now
- [x] #3 Tests on both backends: a hand-written beat with an out-of-range time and a bucket with a wrong-length latency array each leave later minutes and hours rolled up, and prune still deletes old beats afterwards

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0327.05; parent link cleared at triage so the wave can own it.

rollups_of_beats/rollups_of_rollups go through skip_undecodable: Error::Corrupt or a sqlx ColumnDecode error is logged with table and row key and the row is left out; query errors still fail the run before set_watermark. Test a_row_that_does_not_decode_is_left_out_and_the_jobs_move_past_it ran on SQLite and Postgres. The chart query still fails on such a bucket: filed TASK-0370.

<!-- SECTION:NOTES:END -->
