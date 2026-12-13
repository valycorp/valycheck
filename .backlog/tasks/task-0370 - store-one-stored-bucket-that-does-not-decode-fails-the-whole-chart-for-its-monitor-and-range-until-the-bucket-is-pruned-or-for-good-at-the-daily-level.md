---
id: TASK-0370
title: 'store: one stored bucket that does not decode fails the whole chart for its monitor and range until the bucket is pruned, or for good at the daily level'
status: Done
assignee: []
created_date: '2026-12-12 23:36'
updated_date: '2026-12-13 00:08'
labels:
  - code-review-rust
  - cognitive-load
dependencies: []
parent_task_id: 'TASK-0375'
modified_files:
  - crates/store/src/rollup.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/store/src/rollup.rs` (`Store::rollups`, the chart query)

**What**: TASK-0359 made the rollup job log and leave out a stored beat or bucket that does not decode. The chart query `Store::rollups` still decodes every bucket in the range with `?`, so one bucket that does not decode (a histogram of another length after a release changes `LatencyHistogram`'s buckets, a count above u32::MAX) fails the whole chart for that monitor and range, for as long as the bucket is kept (2 days minutely, 32 days hourly, forever daily). The test `a_bad_histogram_is_corrupt` pins today's behaviour.

**Why it matters**: a single bad daily bucket blanks the monitor's year chart for good, with no way past it short of editing the database; the same failure mode TASK-0359 removed from the job, left in the reader.

**Origin**: discovered during TASK-0363 while fixing TASK-0359.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 A chart over a range holding a bucket that does not decode is drawn without that bucket, and the bucket is logged with its row key
- [x] #2 Tests on both backends cover a wrong-length latency array in the charted range

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Store::rollups now decodes through chart_buckets, which leaves out and logs (with its row key, via skip_undecodable) a bucket that does not decode. Test a_bad_histogram_is_corrupt replaced by a_bad_histogram_is_left_out_of_the_chart, run on SQLite and on Postgres (store suite), with a wrong-length latency array between two good daily buckets.
<!-- SECTION:NOTES:END -->
