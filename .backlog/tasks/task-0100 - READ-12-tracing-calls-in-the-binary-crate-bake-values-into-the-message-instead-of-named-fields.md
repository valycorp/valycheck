---
id: TASK-0100
title: 'READ-12: tracing calls in the binary crate bake values into the message instead of named fields'
status: Done
assignee: []
created_date: '2026-12-01 19:49'
updated_date: '2026-12-01 22:38'
labels:
  - code-review-rust
  - readability
dependencies: []
parent_task_id: 'TASK-0153'
modified_files:
  - src/app.rs
  - src/app/alerting.rs
  - src/backup.rs
  - src/jobs.rs
  - src/main.rs
  - src/maintenance.rs
  - src/scheduler.rs
priority: low
ordinal: 1000
dedup_key: 'READ-12:src:tracing-call-sites'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `src/app.rs:46`, `src/app.rs:53`, `src/app/alerting.rs:284`, `src/app/alerting.rs:294`, `src/app/alerting.rs:319`, `src/app/alerting.rs:328`, `src/backup.rs:129`, `src/backup.rs:164`, `src/backup.rs:166`, `src/backup.rs:172`, `src/backup.rs:173`, `src/jobs.rs:46`, `src/jobs.rs:53`, `src/main.rs:51`, `src/maintenance.rs:100`, `src/maintenance.rs:109`, `src/scheduler.rs:248-253`, `src/scheduler.rs:353`, `src/scheduler.rs:359`, `src/scheduler.rs:372`, `src/scheduler.rs:497`, `src/scheduler.rs:515`, `src/scheduler.rs:542`, `src/scheduler.rs:605`, `src/scheduler.rs:609`, `src/scheduler.rs:617`, `src/scheduler.rs:623`, `src/scheduler.rs:645`, `src/scheduler.rs:650`, `src/scheduler.rs:653-659`

<!-- scan confidence: candidates to inspect -->

**What**: Most events interpolate their data into the message text: errors as `"...: {e}"`, paths, counts (`"reloaded {}: {} added, {} changed, {} removed"`), the missed-event count (`"alerting fell behind and missed {missed} scheduler events"`) and health transitions (`"{:?} -> {:?}"`). Several already carry `monitor = %id` as a field and only the error is positional.

**Why it matters**: The transition log line is the binary's audit trail (the e2e harness parses it back out of the text, `tests/e2e/harness.rs:223`); with `from`, `to`, `error`, `path` and counts as fields a collector can filter and aggregate without regexes.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Errors are recorded as an error field and values (paths, counts, from/to health, missed) as named fields, with a constant message
- [x] #2 The e2e harness transition parser still works or reads the fields

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.01; parent link cleared at triage so the finding can join a wave.

All listed events (plus app/tasks.rs) record errors as error=%e and values as named fields (path, deleted, added/changed/removed, missed, receivers, from/to, server.address, signal, deadline, backoff) with constant messages. The transition event is "health changed" with from/to fields; tests/e2e/harness.rs transition_in and the listen-address parser read the fields; plans/PLAN.md wording updated.

<!-- SECTION:NOTES:END -->
