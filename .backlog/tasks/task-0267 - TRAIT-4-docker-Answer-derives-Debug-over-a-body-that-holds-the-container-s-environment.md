---
id: TASK-0267
title: 'TRAIT-4: docker::Answer derives Debug over a body that holds the container''s environment'
status: Done
assignee: []
created_date: '2026-12-05 20:11'
updated_date: '2026-12-06 10:08'
labels:
  - code-review-rust
  - security
dependencies: []
parent_task_id: 'TASK-0299'
modified_files:
  - crates/checks/src/docker.rs
priority: low
ordinal: 1000
dedup_key: 'TRAIT-4:crates/checks/src/docker.rs:Answer'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/checks/src/docker.rs:75-79` (`Answer`, `#[derive(Debug)]` at `:75`)

**What**: `Answer` derives `Debug` over `body: Bytes`, the raw body of `GET /containers/{name}/json`. That document carries the container's whole configuration, `Config.Env` included, so it regularly holds passwords and tokens. The check only ever deserializes `State` out of it (`Inspect`, `docker.rs:126-130`). Nothing in the crate formats an `Answer` with `{:?}`; the derive is unused.

**Why it matters**: The crate is careful about this elsewhere: `Endpoint` has no `Debug` on purpose because a `Url` prints its password (`endpoint.rs:30-31`), and `http::Error::Failed` strips the URL before it can be printed. A derived `Debug` on a buffer of container environment variables is the same leak waiting on one `{:?}` added during debugging, and it would print every secret of the monitored container into a test failure or a log. This is the same shape as TASK-0198 (the `Endpoint` derive), where the fix was to drop the unused derive.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 `docker::Answer` no longer derives `Debug` over the raw inspect body: the derive is removed (as `Endpoint` does), or the body is left out of the output
- [x] #2 The workspace builds without it (`ops verify`), so no `{:?}` of an `Answer` can compile

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
TASK-0299: removed #[derive(Debug)] from docker::Answer, with a doc note that it has no Debug on purpose (the body holds Config.Env). ops verify builds the workspace without it.
<!-- SECTION:NOTES:END -->
