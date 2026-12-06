---
id: TASK-0310
title: 'CONC-8: A resync is not retried when its own store reads fail, so a transition lost to an unreadable monitor stays lost'
status: To Do
assignee: []
created_date: '2026-12-06 08:23'
updated_date: '2026-12-06 15:05'
labels:
  - code-review-rust
  - concurrency
dependencies: []
parent_task_id: 'TASK-0320'
modified_files:
  - src/app/alerting.rs
priority: medium
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `src/app/alerting.rs:439-478` (`Forwarder::missed`, `Forwarder::resync`)

**What**: `Forwarder::hand` reads the monitor of a transition up to `READ_ATTEMPTS` times; once they are used up the transition counts as missed and `resync` brings the open alerts in line with the stored health. `resync` reads the store three times and, when any read fails, logs `alerting not resynchronized` and returns: nothing retries it. The same holds after a `Lagged`. So when the store stays unreadable for longer than the retries (three reads over about 750 ms), the transition is counted but nothing corrects the alerts until a later lag or a restart: a monitor that went down in that window has no open alert until it fails a second time.

**Why it matters**: TASK-0236 accepted a loss that still happens as long as it is counted, which this is. The count makes it visible, not repaired. A store that is away for a few seconds (a failover, a locked file past the busy timeout) is exactly when the resync is needed and exactly when it gives up.

**Origin**: discovered during TASK-0296 while fixing TASK-0236; beyond that task's acceptance criteria.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 A resync whose store reads fail is read again after a capped backoff until it succeeds or the dispatcher stops, on both the lag path and the unreadable-monitor path
- [ ] #2 A test fails the resync's store reads once and asserts the open alerts are brought in line once the reads succeed
<!-- AC:END -->
