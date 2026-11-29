---
id: TASK-0039
title: 'notify: Webhook and Alertmanager receivers'
status: Done
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-29 13:02'
labels:
  - phase-3
  - notify
  - receiver
dependencies:
  - TASK-0035
parent_task_id: 'TASK-0004'
modified_files:
  - crates/notify/src/webhook.rs
  - crates/notify/src/alertmanager.rs
priority: high
ordinal: 1000
dedup_key: 'plan-p3-webhook'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Webhook: POST Alertmanager webhook v4 JSON body (version, groupKey, status, receiver, groupLabels, commonLabels, alerts[]) so existing consumers work; optional headers/basic auth, timeout, retries. Alertmanager receiver: POST alerts to `{url}/api/v2/alerts` with startsAt/endsAt/generatorURL, handing routing to it.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Mock HTTP tests assert exact JSON payloads for both
- [x] #2 Non-2xx is recorded as a failed send

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
From TASK-0035: WebhookReceiver/AlertmanagerReceiver have only `url: HttpUrl` (shape-checked http(s) URL); add headers/basic auth/timeout there. The alert fingerprint already matches Alertmanager's, so the webhook body's fingerprint field can use Fingerprint's Display.

From TASK-0037: WebhookReceiver::render(&Context::new(&notification, base_url)) returns the POST body: Alertmanager's v4 webhook JSON by default (snapshot in crates/notify/src/snapshots), or the user's `body` template. Send it as application/json.

Done in crates/notify/src/{http,webhook,alertmanager}.rs (+ config fields in receiver.rs). Config: webhook gains headers, basic_auth { username, password }, timeout (default 10s), retries (default 2, max 5); alertmanager gains timeout, retries and ends_after (firing alerts' endsAt = send time + ends_after, default 5h; see PLAN Decisions). Deviations: no password_env / header-from-env (webhook URLs carry secrets anyway); redirects are not followed (3xx = failed send). Notifier is implemented per receiver (WebhookNotifier::new(receiver, base_url), AlertmanagerNotifier::new(receiver, base_url)); the Notifier the dispatcher gets, which picks the receiver by Notification::receiver, is left to the wiring (TASK-0027) since the email receiver lands in parallel.

<!-- SECTION:NOTES:END -->
