---
id: TASK-0243
title: 'CL-3: ends_after is documented as needing to exceed the route''s repeat, but no code checks it, so Alertmanager can resolve and re-fire an alert between repeats'
status: Done
assignee: []
created_date: '2026-12-05 20:08'
updated_date: '2026-12-06 09:00'
labels:
  - code-review-rust
  - cl
dependencies: []
parent_task_id: 'TASK-0303'
modified_files:
  - crates/notify/src/route.rs
  - crates/notify/src/lib.rs
  - crates/notify/src/receiver.rs
priority: medium
ordinal: 1000
dedup_key: 'CL-3:crates/notify/src/lib.rs:Alerting::new'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/notify/src/receiver.rs:150-158` (`AlertmanagerReceiver::ends_after` and its doc), `crates/notify/src/alertmanager.rs:22-25` and `:61-74` (`DEFAULT_ENDS_AFTER`, `body`), `crates/notify/src/route.rs:588-606` (`check_timing`), `crates/notify/src/lib.rs:81-95` (`Alerting::new`)

**What**: the `ends_after` doc says "Keep it above the route's `repeat`, or Alertmanager resolves the alert between repeats", and the default is 5h "so a repeat lands before it" with the default `repeat` of 4h. Nothing enforces the relation. `Alerting::new` validates the receivers and the routes together (unique names, receivers exist, timings), `check_timing` rejects a `repeat` shorter than `group_interval`, but the pair `ends_after`/`repeat` is left to the operator, and a route inherits its receiver while setting its own `repeat`.

With `repeat = \"24h\"` on any route that reaches an Alertmanager receiver and the default `ends_after`, each firing alert is posted with `endsAt` = send + 5h; valycheck posts again at 24h, so Alertmanager resolves the alert at 5h and gets it firing again at 24h: a resolved notification followed by a new firing one, every day, for as long as the monitor is down.

**Why it matters**: CL-3 (a precondition that the code relies on but does not make explicit). The crate's rule is that configuration is checked once, at the edge (AGENTS.md, principle 3); here the edge has both values in hand and lets a combination through that the crate's own documentation says is wrong. The result is repeated resolved/firing flaps in whatever Alertmanager pages, with nothing in valycheck's send history to say why.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Alerting::new rejects a configuration where a route's effective repeat (own or inherited) is not shorter than the ends_after of the Alertmanager receiver it reaches, with a new AlertingError variant whose message names the route, the receiver, the repeat and the ends_after
- [x] #2 Tests cover: rejected when repeat >= ends_after, accepted when repeat < ends_after, and a child route that inherits the receiver and sets its own repeat
- [x] #3 The ends_after doc no longer asks the operator to keep the relation by hand; it says the configuration is rejected otherwise

<!-- AC:END -->
