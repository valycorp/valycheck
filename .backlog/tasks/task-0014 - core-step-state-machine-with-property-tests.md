---
id: TASK-0014
title: 'core: `step` state machine with property tests'
status: Done
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-28 22:31'
labels:
  - phase-1
  - core
dependencies:
  - TASK-0013
parent_task_id: 'TASK-0002'
modified_files:
  - crates/core/src/step.rs
priority: high
ordinal: 1000
dedup_key: 'plan-p1-step'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
`pub fn step(prev: Health, outcome: &Outcome, retries: u8) -> (Health, Option<Transition>)`. All retry/pending/important-beat logic lives here. Define `Transition { from, to, at }`; it is the only notification trigger. Decide and document Maintenance/Paused semantics (outcomes ignored, no transitions while Paused).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Table tests for up→pending→down with retries=0..N, recovery, flapping
- [x] #2 proptest: no Transition without a state change; Down only after retries+1 consecutive failures
- [x] #3 Pause/Maintenance never emit Transitions on outcomes

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
step takes an extra at: Timestamp (Transition needs a time; Outcome has none). A Transition is a change of health kind (Up/Pending/Down); pending attempt increments are not transitions. Maintenance/Paused ignore outcomes; caller sets them and a monitor leaving either restarts from Up. Recorded in plans/PLAN.md Decisions.
<!-- SECTION:NOTES:END -->
