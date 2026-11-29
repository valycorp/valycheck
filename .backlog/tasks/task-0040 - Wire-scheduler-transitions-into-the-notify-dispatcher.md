---
id: TASK-0040
title: 'Wire scheduler transitions into the notify dispatcher'
status: To Do
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-29 15:08'
labels:
  - phase-3
  - integration
dependencies:
  - TASK-0036
  - TASK-0038
  - TASK-0039
  - TASK-0027
parent_task_id: 'TASK-0004'
modified_files:
  - src/main.rs
priority: high
ordinal: 1000
dedup_key: 'plan-p3-wire'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Binary subscribes the dispatcher to scheduler transitions; config reload updates routes/receivers live; notification send results feed the `/metrics` counters registered in phase 1.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 E2E: fixture monitor goes down → one webhook + one email; recovers → one resolved each
- [ ] #2 Reloading routes takes effect without restart
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
From TASK-0026 (feat/metrics): the counter is valycheck_notifications_total{receiver, result}; call Metrics::record_notification(receiver_name, sent_ok) with the same Metrics the web server serves.
From TASK-0036: build the dispatcher with Dispatcher::new(file.alerting.routes().clone(), store.clone(), <Notifier impl>, Clock::system(), shutdown.clone()) and spawn dispatcher.run(). Subscribe to the scheduler's events before it starts and forward: Event::Transition { monitor, transition } -> handle.transition(&monitor (load it from the store by id), transition); Event::State { health: Paused | Maintenance } -> handle.resolve(&monitor, Timestamp::now()) (a removed file monitor is restarted Paused, so this also covers removal and startup with an open alert); a UI delete must call handle.resolve before store.delete_monitor (alerts rows cascade with the monitor). The Notifier impl looks up Alerting::receiver(&notification.receiver) and sends with the TASK-0038/0039 receivers; its Err(String) lands in the notifications log. Route reload: the dispatcher takes routes only at construction; live reload needs a new input (e.g. DispatchHandle::set_routes) that regroups open alerts.

From TASK-0027 (feat/wire-binary): the wiring lives in src/app.rs::run (main.rs only dispatches). Subscribe the dispatcher with handle.subscribe() before tokio::spawn(scheduler.run()) there, and pass the shared `metrics` to the Notifier for Metrics::record_notification. The rustls ring provider is installed in main before app::run, so reqwest receivers can use rustls-no-provider. tests/e2e/harness.rs (Sandbox, Valycheck::start/expect/stop, request) and tests/e2e/fixtures.rs are reusable for the webhook/SMTP e2e.

From TASK-0041 (feat/alerts-page), wire in src/app.rs: (1) AppState::with_alert_events(tx) with tx: tokio::sync::broadcast::Sender<valycheck_web::AlertChanged> (AlertChanged { monitor: MonitorId }); send on it after every successful stored alert change, e.g. give the Dispatcher an AlertStore wrapper around Store whose save_alert forwards to Store then tx.send(AlertChanged { monitor }) (ignore the no-subscriber error). (2) AppState::with_receivers(file.alerting.receivers()) (read-only; on SIGHUP reload the page keeps the startup receivers unless the state is rebuilt). (3) AppState::with_test_sender(Arc<dyn valycheck_web::TestSender>): implement fn send_test<'a>(&'a self, receiver: &'a str) -> TestFuture<'a> by building a sample firing Notification for that receiver and sending it with the same Notifier the dispatcher uses; Err(String) is shown and logged. The web logs each test itself (Store::record_send, group key valycheck_web::TEST_GROUP_KEY = "test", nothing firing), so the Notifier must not log it again; it does not call Metrics::record_notification for tests.

<!-- SECTION:NOTES:END -->
