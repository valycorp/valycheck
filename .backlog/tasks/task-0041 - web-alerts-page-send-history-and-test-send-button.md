---
id: TASK-0041
title: 'web: alerts page, send history and test-send button'
status: Done
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-29 15:08'
labels:
  - phase-3
  - web
  - ui
dependencies:
  - TASK-0036
  - TASK-0038
  - TASK-0039
  - TASK-0029
  - TASK-0028
parent_task_id: 'TASK-0004'
modified_files:
  - crates/web/src/views/alerts.rs
priority: medium
ordinal: 1000
dedup_key: 'plan-p3-ui'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Alerts page: firing / resolved / history, live via SSE from the same Alert stream. Receivers page (read-only, from TOML) with "send test" (htmx POST) and per-receiver send history.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Handler tests for alerts list and test-send (fake receiver)
- [x] #2 SSE pushes new alerts

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
From TASK-0040 (feat/alert-wiring): the binary holds the dispatcher's DispatchHandle (src/app/alerting.rs, Alerts::handle) and one composite Notifier, app::alerting::Receivers (Clone; implements valycheck_notify::Notifier by receiver name, records valycheck_notifications_total). For the web trait (test send, alerts list): implement it in the binary over Receivers (call notify with a synthetic Notification for the receiver) and/or DispatchHandle, add an accessor on Alerts (e.g. Alerts::receivers()), and wire it in app::web_state with your with_* builder. Send history and alerts are in the store (alerts, notifications tables). No web trait existed when TASK-0040 landed, so none is implemented.
Done: crates/web/src/alerts.rs (routes /alerts, /alerts/events SSE, /receivers, POST /receivers/test; AlertChanged, TestSender, TestFuture, TEST_GROUP_KEY), crates/web/src/views/alerts.rs, AppState::with_alert_events / with_receivers / with_test_sender, store queries Store::alert_history, resolved_alerts, sends_to (no migration). Alert events are not on the scheduler's event stream, so the page follows its own AlertChanged broadcast (wiring note on TASK-0040). Test sends are logged in the notifications table under group key "test". Receiver URLs are shown as scheme+host only. No nav link for /receivers (linked from /alerts) to keep the layout snapshot unchanged. Receivers are fixed at startup (no live reload on the page).
<!-- SECTION:NOTES:END -->
