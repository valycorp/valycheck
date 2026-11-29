---
id: TASK-0040
title: 'Wire scheduler transitions into the notify dispatcher'
status: Done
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
- [x] #1 E2E: fixture monitor goes down → one webhook + one email; recovers → one resolved each
- [x] #2 Reloading routes takes effect without restart

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
From TASK-0026 (feat/metrics): the counter is valycheck_notifications_total{receiver, result}; call Metrics::record_notification(receiver_name, sent_ok) with the same Metrics the web server serves.
From TASK-0036: build the dispatcher with Dispatcher::new(file.alerting.routes().clone(), store.clone(), <Notifier impl>, Clock::system(), shutdown.clone()) and spawn dispatcher.run(). Subscribe to the scheduler's events before it starts and forward: Event::Transition { monitor, transition } -> handle.transition(&monitor (load it from the store by id), transition); Event::State { health: Paused | Maintenance } -> handle.resolve(&monitor, Timestamp::now()) (a removed file monitor is restarted Paused, so this also covers removal and startup with an open alert); a UI delete must call handle.resolve before store.delete_monitor (alerts rows cascade with the monitor). The Notifier impl looks up Alerting::receiver(&notification.receiver) and sends with the TASK-0038/0039 receivers; its Err(String) lands in the notifications log. Route reload: the dispatcher takes routes only at construction; live reload needs a new input (e.g. DispatchHandle::set_routes) that regroups open alerts.

From TASK-0027 (feat/wire-binary): the wiring lives in src/app.rs::run (main.rs only dispatches). Subscribe the dispatcher with handle.subscribe() before tokio::spawn(scheduler.run()) there, and pass the shared `metrics` to the Notifier for Metrics::record_notification. The rustls ring provider is installed in main before app::run, so reqwest receivers can use rustls-no-provider. tests/e2e/harness.rs (Sandbox, Valycheck::start/expect/stop, request) and tests/e2e/fixtures.rs are reusable for the webhook/SMTP e2e.

Done in feat/alert-wiring. config: optional top-level [smtp] (FileConfig::smtp); a config with an email receiver and no [smtp] is rejected; --check-config prints smtp = host:port. Binary: src/app/alerting.rs (declared from app.rs, so main.rs is untouched): Alerts::start builds the Mailer once (password_env read at startup), one composite Notifier (Receivers: by receiver name to EmailNotifier / WebhookNotifier / AlertmanagerNotifier, each send counted with Metrics::record_notification), spawns the Dispatcher; alerting::forward hands Event::Transition (monitor loaded from the store) to handle.transition and Event::State{Paused|Maintenance} to handle.resolve. src/control.rs: Control (scheduler Handle + DispatchHandle) is the web's MonitorControl; remove stops the monitor, then resolves its alert and waits until it is stored, before the web deletes the row. SIGHUP: monitors removed from the file are resolved; receivers are rebuilt when [[receiver]]/[[route]]/[smtp] changed (mailer rebuilt only when [smtp] changed; a build error keeps the running receivers and routes) and routes go to the new DispatchHandle::set_routes, which regroups open and not-yet-notified resolved alerts. notify: DispatchHandle::resolve now returns once the resolution is stored; Groups::alerts. Tests: e2e tests/e2e/alerting.rs (real binary, webhook recorder + fake SMTP: down -> one webhook + one email, up -> one resolved each, notification metrics; SIGHUP reroutes the open alert to another receiver without restart), dispatch unit test for set_routes regrouping, control test for resolve-before-delete, config tests for [smtp]. Deviations: a receiver that loses a group on reload is not told it resolved (as Alertmanager); a monitor deleted in the UI after its resolved notification was queued but before it was sent loses that notification on a restart (its alert rows cascade). Recorded in plans/PLAN.md Decisions.
From TASK-0041 (feat/alerts-page), wire in src/app.rs: (1) AppState::with_alert_events(tx) with tx: tokio::sync::broadcast::Sender<valycheck_web::AlertChanged> (AlertChanged { monitor: MonitorId }); send on it after every successful stored alert change, e.g. give the Dispatcher an AlertStore wrapper around Store whose save_alert forwards to Store then tx.send(AlertChanged { monitor }) (ignore the no-subscriber error). (2) AppState::with_receivers(file.alerting.receivers()) (read-only; on SIGHUP reload the page keeps the startup receivers unless the state is rebuilt). (3) AppState::with_test_sender(Arc<dyn valycheck_web::TestSender>): implement fn send_test<'a>(&'a self, receiver: &'a str) -> TestFuture<'a> by building a sample firing Notification for that receiver and sending it with the same Notifier the dispatcher uses; Err(String) is shown and logged. The web logs each test itself (Store::record_send, group key valycheck_web::TEST_GROUP_KEY = "test", nothing firing), so the Notifier must not log it again; it does not call Metrics::record_notification for tests.

<!-- SECTION:NOTES:END -->
