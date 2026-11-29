---
id: TASK-0039
title: 'notify: Webhook and Alertmanager receivers'
status: To Do
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-29 12:24'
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
- [ ] #1 Mock HTTP tests assert exact JSON payloads for both
- [ ] #2 Non-2xx is recorded as a failed send
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
From TASK-0035: WebhookReceiver/AlertmanagerReceiver have only `url: HttpUrl` (shape-checked http(s) URL); add headers/basic auth/timeout there. The alert fingerprint already matches Alertmanager's, so the webhook body's fingerprint field can use Fingerprint's Display.

From TASK-0037: WebhookReceiver::render(&Context::new(&notification, base_url)) returns the POST body: Alertmanager's v4 webhook JSON by default (snapshot in crates/notify/src/snapshots), or the user's `body` template. Send it as application/json.

<!-- SECTION:NOTES:END -->
