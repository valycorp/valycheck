---
id: TASK-0315
title: 'CONC-1: Receivers::replace keeps every old sender the new config does not name, so a removed receiver keeps receiving notifications until the process restarts'
status: To Do
assignee: []
created_date: '2026-12-06 09:00'
updated_date: '2026-12-06 15:05'
labels:
  - code-review-rust
  - concurrency
dependencies: []
parent_task_id: 'TASK-0319'
modified_files:
  - src/app/alerting.rs
priority: high
ordinal: 1000
dedup_key: 'CONC-1:src/app/alerting.rs:Receivers::replace'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `src/app/alerting.rs:119` (`Receivers::replace`), read by `Receivers::notify`

**What**: `Receivers::replace` swaps in the reloaded senders but, for every old sender the new set does not name, puts the old one back (`senders.entry(name).or_insert_with(...)`). The doc says why: until the dispatcher has the new routes a group may still flush to one of them. Nothing ever removes them afterwards, so a receiver deleted from `valycheck.toml` stays in the registry, and `Receivers::notify` still sends to it, for the life of the process.

**Why it matters**: SIGHUP is documented as a live reload. An operator who removes a receiver and reloads believes it is gone; alerts keep going to it until a restart. The web half is fixed (TASK-0288: `/receivers` lists only the configured receivers once the root crate publishes them), so the page and the dispatcher then disagree about which receivers exist.

**Scope**: the root-crate half of TASK-0288, which that task names and does not cover. The window `replace` protects (a group flushing to an old receiver between the sender swap and `set_routes`) still needs an answer: for example drop the unnamed senders once `dispatch.set_routes` has taken the new routes, or route by name through the applied config.

**Origin**: split out of TASK-0288 (code-review wave TASK-0307), whose acceptance criterion 5 asks for it to be tracked separately.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 After a reload that removes a receiver, the running receiver registry no longer names it: a notification for a group routed only to the new receivers is not sent to the removed one.
- [ ] #2 A receiver still named by the routes in force during the swap (a group flushing between the sender swap and set_routes) is not lost.
- [ ] #3 A test reloads the receivers with one removed and checks it is gone once the new routes are in place.
<!-- AC:END -->
