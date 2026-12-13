---
id: TASK-0373
title: 'CONC-8: a removed monitor''s last transition can reach the dispatcher after its resolve when the alert forwarder is behind'
status: Done
assignee: []
created_date: '2026-12-12 23:39'
updated_date: '2026-12-13 00:12'
labels:
  - code-review-rust
  - concurrency
dependencies: []
parent_task_id: 'TASK-0377'
modified_files:
  - src/control.rs
  - src/app.rs
  - src/app/alerting.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `src/control.rs` (`Control::remove`), `src/app.rs` (`Reloader::reload`), `src/app/alerting.rs` (`Forwarder::run`)

**What**: After TASK-0335, `Control::remove` and the reloader resolve a removed monitor's alert only once the supervisor has stopped its task, so every beat and transition of that task is published to the event broadcast before the resolve. The alert forwarder, though, reads that broadcast on its own task and hands each transition to the dispatcher through its own channel, while the resolve goes to the dispatcher directly through `DispatchHandle::resolve`. A Down transition published just before the task stopped can still be in the broadcast queue, not yet handed over, when the resolve reaches the dispatcher; the dispatcher then sees the resolve first and the transition after it, and opens an alert nothing resolves (for a monitor that left the config it stays paused, so no event ever resolves it).

**Why it matters**: The window is much narrower than the one TASK-0335 closed (it needs the forwarder to be behind at the moment of the remove), but when hit it sends a "down" notification for a removed monitor that is never followed by a resolve.

**Origin**: discovered during TASK-0365 while fixing TASK-0335.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 The resolve of a removed monitor's alert is ordered after every transition its task published (for example routed through the forwarder, or the forwarder drained up to the remove before resolving)
- [x] #2 A test with a forwarder that is behind removes a monitor whose Down transition is still queued and sees no open alert afterwards

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Removed monitors' resolves now go through the alert forwarder (app::alerting::Resolver): the forwarder hands on every event queued when the removal arrived, then resolves, so the dispatcher sees each of the stopped task's transitions first. Control::remove and Reloader::reload (via Alerts::resolve_removed) use it; with no forwarder running it resolves at the dispatcher directly. The forwarder's select is biased toward removals. Test: a_removed_monitor_whose_down_transition_is_still_queued_is_left_with_no_open_alert (fails deterministically without the drain).
<!-- SECTION:NOTES:END -->
