---
id: TASK-0027
title: 'Wire the binary and add per-kind fixture end-to-end tests'
status: Done
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-29 13:09'
labels:
  - phase-1
  - integration
dependencies:
  - TASK-0017
  - TASK-0018
  - TASK-0019
  - TASK-0025
  - TASK-0026
  - TASK-0021
parent_task_id: 'TASK-0002'
modified_files:
  - src/main.rs
  - tests/
priority: high
ordinal: 1000
dedup_key: 'plan-p1-e2e'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
main.rs wiring: config → store → scheduler → web, rollup job, SIGHUP reload. Integration tests per check kind with fixture servers: up / down / flapping / slow / retries produce the expected transition sequences end to end (store contents + broadcast events). This closes the phase-1 "done when".
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Per-kind e2e tests pass under nextest
- [x] #2 `valycheck --config example.toml` runs and serves /metrics/monitors
- [x] #3 Committed example `valycheck.toml`

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
From TASK-0021: schedule Store::roll_up(Timestamp::now()) then Store::prune(now, VALYCHECK_RETENTION) on an interval (e.g. every minute); both are idempotent and safe to run concurrently (BEGIN IMMEDIATE).
From TASK-0028 (feat/web-auth): build the web state with valycheck_web::AppState::new(store, AuthConfig { secure_cookie }) and add a flag such as VALYCHECK_SECURE_COOKIE (default true) for plain-HTTP deployments. Add the `valycheck admin set-password` subcommand here (hash with argon2id like web's auth::hash_password, which can be made pub; it needs a Store method to replace the admin and should delete all rows from tower_sessions so old sessions die). Pass base_url to web if the CSRF Origin check should accept a proxied host.
From TASK-0023 (feat/scheduler): src/main.rs already opens the store in data_dir/valycheck.db, syncs file monitors into it, runs Scheduler with the Checks runner, installs SIGINT/SIGTERM shutdown and SIGHUP reload (Reloader), initialises tracing from VALYCHECK_LOG and logs transitions (scheduler::log_transitions). Still to wire: web server (AppState gets scheduler::Handle for commands and subscribe()), rollup/retention job.

From TASK-0031 (feat/monitor-list): give the web state the scheduler's broadcast with AppState::with_events(sender). scheduler::Handle keeps its broadcast::Sender<Event> private; add an accessor (e.g. Handle::events() -> broadcast::Sender<Event>) when wiring. Event now lives in valycheck_core::Event.
From TASK-0025: wire the push endpoint with AppState::with_push(handle.pushes()) and drop the cfg_attr(not(test), expect(dead_code)) on scheduler::Handle::pushes.
From TASK-0026 (feat/metrics): create one valycheck_web::Metrics and pass clones to Scheduler::with_metrics (remove its expect(dead_code)) and AppState::with_metrics, so /metrics shows scheduler data. Optional bearer token for /metrics and /metrics/monitors (e.g. VALYCHECK_METRICS_TOKEN): not implemented; check Authorization: Bearer in the two handlers in crates/web/src/metrics.rs, compared in constant time.
From TASK-0033 (feat/monitor-crud): wire the web state with .with_monitor_control(Arc::new(handle.clone())) (MonitorControl is implemented for scheduler::Handle in src/control.rs) and .with_base_url(&base_url) when VALYCHECK_BASE_URL is set, so push URLs are absolute.

From TASK-0048 (feat/status-pages): pass the file's status pages to the web state with .with_status_pages(file.status_pages.clone()) (FileConfig::status_pages, type valycheck_web::StatusPage). They are read once; to pick up [[status_page]] changes on SIGHUP the state would need a shared handle (e.g. Arc<RwLock<Arc<[StatusPage]>>>) instead, not done.

Done in feat/wire-binary. Wiring in src/app.rs (store, scheduler with one shared Metrics, web server with with_events/with_push/with_monitor_control/with_base_url/with_metrics_token, transition log, SIGHUP Reloader); src/main.rs only parses settings and dispatches (admin subcommand, --check-config, run). Upkeep job src/jobs.rs: roll_up then prune(VALYCHECK_RETENTION) at startup and every minute, cancellable on shutdown, timed into valycheck_store_query_duration_seconds{query=roll_up|prune}. New settings: VALYCHECK_SECURE_COOKIE (default true, boolish), VALYCHECK_METRICS_TOKEN (Secret type, redacted in Debug and --check-config). Web: AppState::with_metrics_token (401 + WWW-Authenticate: Bearer on /metrics and /metrics/monitors, constant-time compare); CSRF also accepts Origin == origin of VALYCHECK_BASE_URL (csrf now from_fn_with_state); check_credentials and hash_password are pub. Store: Store::replace_admin (upsert admin + DELETE FROM tower_sessions in one transaction). valycheck admin set-password [--username] reads one stdin line (prompted twice and echoed on a terminal; no tty dependency). Handle::events() added; expect(dead_code) on Handle::pushes, Scheduler::with_metrics, Retention::as_duration removed. rustls ring provider installed at startup (root now depends on rustls with ring). The binary logs "listening on http://<addr>" so --listen 127.0.0.1:0 works. Example config: examples/valycheck.toml (every kind, two receivers, two routes). E2E: tests/e2e (real binary, temp data dir, ephemeral ports; fixtures: HTTP server, TCP open/closed/flapping port, UDP DNS responder via hickory proto, push via /push/{token}); assertions on stored beats and on the logged transitions (the event stream), and every test ends with SIGTERM and a clean exit. Deviations: ping has only an up case (gated like the unit test: skipped when no ICMP socket is permitted), TCP has no slow case (connect cannot be slowed short of the 10s timeout); DNS slow means a slow answer within the timeout stays up with its latency recorded; push slow means a late push (window passes). SIGHUP reload is tested end to end. Not done here: notify dispatcher wiring (TASK-0040). Recorded in plans/PLAN.md Decisions.

From TASK-0038 (feat/receiver-email): add an optional top-level `[smtp]` table to the config file as `smtp: Option<valycheck_notify::Smtp>` and reject a config with an email receiver but no [smtp]. Build `valycheck_notify::Mailer::new(&smtp)?` at startup (reads password_env once; fails if unset) and `EmailNotifier::new(mailer, &alerting, base_url)`. EmailNotifier implements Notifier only for email receivers (errors for other names), so the Dispatcher's notifier should be a small composite that routes by receiver kind (alerting.receiver(name)) to the email / webhook / alertmanager notifiers.

From TASK-0039 (feat/receiver-webhook): the dispatcher takes one Notifier, so the binary needs a small notifier that looks up Notification::receiver in Alerting::receivers() and delegates: Receiver::Webhook(r) -> valycheck_notify::WebhookNotifier::new(r, base_url), Receiver::Alertmanager(r) -> AlertmanagerNotifier::new(r, base_url) (build them once at startup/reload, keyed by name), Email -> TASK-0038's sender. base_url is VALYCHECK_BASE_URL or empty.

Done in feat/status-pages (merge with main): src/app.rs passes the file's status pages to the web state with .with_status_pages(file.status_pages.clone()), so /status/<slug> is served by the binary without a login; covered end to end by tests/e2e/binary.rs a_configured_status_page_is_public. Reloading [[status_page]] on SIGHUP is still not done (pages are read once at startup).

<!-- SECTION:NOTES:END -->
