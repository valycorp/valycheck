---
id: TASK-0136
title: 'ERR-10: TestSender and MaintenanceControl report failure as Result<(), String>'
status: Done
assignee: []
created_date: '2026-12-01 19:50'
updated_date: '2026-12-01 22:32'
labels:
  - code-review-rust
  - idioms
dependencies: []
parent_task_id: 'TASK-0162'
modified_files:
  - crates/web/src/alerts.rs
  - crates/web/src/maintenance.rs
priority: low
ordinal: 1000
dedup_key: 'ERR-10:crates/web/src/alerts.rs:TestFuture'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/web/src/alerts.rs:56` (`TestFuture<'a>` = future of `Result<(), String>`), `crates/web/src/maintenance.rs:46` (`fn refresh(&self) -> MaintenanceFuture<'_, Result<(), String>>`)

**What**: The two public traits the binary implements carry their failure as a `String`. `MonitorControl` next to them already has a typed error (`SchedulerStopped`).

**Why it matters**: Implementors must flatten their own errors to text at the trait boundary, losing the chain; the web side can only display or store the text (`alerts.rs:234` clones it into the send record).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Both traits return an error type implementing `std::error::Error` (a boxed `dyn Error + Send + Sync` or a small enum), and the web renders it with `Display` where it shows or records the message

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.06; parent link cleared at triage so the finding can join a wave.

New valycheck_web::ControlError = Box<dyn Error + Send + Sync>; TestFuture and MaintenanceControl::refresh return it. Binary maintenance refresh/publish now return valycheck_store::Result and pass the store error through; the TestSender impl boxes the notifier String (Notifier itself is out of scope).

<!-- SECTION:NOTES:END -->
