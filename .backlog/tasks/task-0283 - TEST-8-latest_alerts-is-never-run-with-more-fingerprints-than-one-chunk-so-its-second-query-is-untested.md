---
id: TASK-0283
title: 'TEST-8: latest_alerts is never run with more fingerprints than one chunk, so its second query is untested'
status: Done
assignee: []
created_date: '2026-12-05 20:17'
updated_date: '2026-12-06 08:52'
labels:
  - code-review-rust
  - test-quality
dependencies: []
parent_task_id: 'TASK-0306'
modified_files:
  - crates/store/src/alerts.rs
priority: low
ordinal: 1000
dedup_key: 'TEST-8:crates/store/src/alerts.rs:Store::latest_alerts'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/store/src/alerts.rs:19` (`LATEST_CHUNK = 500`), `:181` (`Store::latest_alerts`); the cases are `:386` (`latest_alerts_follow_the_order_given`) and `:378`, `:383` in the episode test

**What**: `latest_alerts` splits its input into chunks of 500 and runs one query per chunk, then orders the result by the input. No test hands it more than four fingerprints, so only the first chunk is ever built and run. A wrong boundary (an off-by-one in `chunks`, a query that does not parse once it closes its list, a result lost between chunks) would pass every existing test and fail on the first caller with 501 alerts.

**Why it matters**: the chunking exists for the parameter limit of each backend (SQLite's bound-parameter count and Postgres's 65 535), which is exactly the kind of edge a small case never reaches. A case just over the limit is cheap: a few hundred episodes of a few monitors in one transaction.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 A store test calls latest_alerts with LATEST_CHUNK + 1 fingerprints, some without an episode and some duplicated, and asserts the order and the count
- [x] #2 The case runs on SQLite and in the Postgres suite

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
New store case `latest_alerts_ask_for_more_fingerprints_than_one_chunk`: 301 episodes, then `LATEST_CHUNK + 1` fingerprints with most having no episode, one duplicate and the 501st in the second chunk; asserts order (302->301 as counted: 299 + duplicate + second chunk) and count. Runs on SQLite and in the Postgres suite.

Correction to the note above: the count asserted is 301, which is 299 first-chunk episodes (1..=300 without 250, whose slot asks for 7 again) + 7 a second time + 777 from the second chunk.

<!-- SECTION:NOTES:END -->
