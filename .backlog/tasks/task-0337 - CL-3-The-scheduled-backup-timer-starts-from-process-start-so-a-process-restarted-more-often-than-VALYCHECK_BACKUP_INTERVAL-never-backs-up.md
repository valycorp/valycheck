---
id: TASK-0337
title: 'CL-3: The scheduled backup timer starts from process start, so a process restarted more often than VALYCHECK_BACKUP_INTERVAL never backs up'
status: Done
assignee: []
created_date: '2026-12-12 17:27'
updated_date: '2026-12-12 23:38'
labels:
  - code-review-rust
  - structure
dependencies: []
parent_task_id: 'TASK-0365'
modified_files:
  - src/backup.rs
priority: medium
ordinal: 1000
dedup_key: 'CL-3:src/backup.rs:scheduled'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `src/backup.rs:93` (`scheduled`)

**What**: `scheduled` builds `tokio::time::interval(every)`, discards the immediate first tick (`src/backup.rs:100-102`) and makes the first backup one full interval after the process started. Nothing looks at the backups already in `<data_dir>/backups`, although their names carry their UTC time (`PREFIX` + `TIME` + `SUFFIX`, parsed again by `is_backup`, `src/backup.rs:181-185`), so the age of the newest one is known.

The timer therefore assumes the process stays up longer than the interval. With `VALYCHECK_BACKUP_INTERVAL=1d` and a host that reboots nightly, a container that is redeployed daily, or a package upgrade that restarts the service, every run ends before its first backup is due and no backup is ever written. Nothing reports it: the only log line is "scheduled backups on" at each start.

**Why it matters**: Backups are the recovery path for the store, and the failure is silent and looks like the feature working. The doc comment states the behaviour ("first one `every` from now") but not its consequence, and the precondition (uptime longer than the interval) is nowhere checked or documented for the operator.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 After a restart the first scheduled backup is due when the newest existing scheduled backup is one interval old (at once when there is none or it is older), not one interval after process start
- [x] #2 A test starts the job with a newest backup older than the interval and sees a backup made without waiting a full interval, and with a fresh one sees none made early
- [x] #3 Restarting more often than the interval still produces a backup every interval

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0327.01; parent link cleared at triage so the wave can own it.

backup::scheduled now starts its interval at first_due(newest backup in the directory, every, now): every after the newest scheduled backup, at once when there is none or it is older; a future-stamped one counts as now. backup_time parses the name. Tests: the_first_backup_is_due_an_interval_after_the_newest, a_restart_backs_up_at_once_when_the_newest_backup_is_older_than_the_interval, a_restart_does_not_back_up_early_when_the_newest_backup_is_fresh.

<!-- SECTION:NOTES:END -->
