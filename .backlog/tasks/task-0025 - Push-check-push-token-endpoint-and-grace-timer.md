---
id: TASK-0025
title: 'Push check: /push/{token} endpoint and grace timer'
status: Done
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-29 12:17'
labels:
  - phase-1
  - checks
  - web
dependencies:
  - TASK-0024
  - TASK-0023
  - TASK-0020
parent_task_id: 'TASK-0002'
modified_files:
  - crates/web/src/push.rs
  - src/scheduler.rs
priority: high
ordinal: 1000
dedup_key: 'plan-p1-push'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Passive check. `GET/POST /push/{token}` (random 128-bit+ token per monitor, constant-time compare, optional `status`/`msg`/`ping` query) records an Up outcome. Scheduler side: the monitor task waits for a push or the grace period; on grace expiry it records Down. No auth beyond the token.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Push within grace keeps Up; missing push → Pending/Down per retries
- [x] #2 Unknown token → 404 without timing leak

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
From TASK-0018 (PR #9): checks::run returns a Down "push checks are passive" outcome for Push; the scheduler must never call run for Push monitors.

From TASK-0028: /push/* is public in the auth guard and exempt from the CSRF check, so POST /push/{token} from scripts works without HX-Request/Origin.
From TASK-0023 (feat/scheduler): the push hook is in src/scheduler.rs watch(): for Check::Push the task only waits on its cancel token. Replace that with the push wait/grace timer; feed outcomes through Shared::record so beats, step and events stay in one place. The push endpoint will need a way to reach the monitor task (e.g. a per-monitor channel held by the supervisor).

Done in feat/push-check. Web: crates/web/src/push.rs adds GET/POST /push/{token} (query status=up|down, msg, ping in ms as a number; 400 on a malformed query, 404 "unknown push token") and the PushSink trait (AppState field, AppState::with_push; without a sink every token is unknown). Core: PushCheck::accepts (constant-time compare; only a length mismatch returns early) and PushCheck::window (interval + grace). Scheduler: Pushes (the PushSink impl) holds one inbox per running push monitor, opened in start() and closed in stop(); push scans every inbox without stopping at a match. The task waits for a push or the window; the window restarts after every push and every miss, so missed windows step through retries (Pending then Down, reason "no push within <window>"). Decisions: a paused push monitor keeps its inbox, so its pushes get 200 and are dropped; msg is capped at 256 chars; a down push without msg has reason "pushed down"; the binary now depends on valycheck-web (to implement PushSink). Handle::pushes() is unused outside tests until TASK-0027 wires it (cfg_attr expect(dead_code)).

<!-- SECTION:NOTES:END -->
