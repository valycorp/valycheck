---
id: TASK-0004
title: 'Phase 3: Alerting'
status: Done
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-29 16:17'
labels:
  - phase-3
  - epic
dependencies: []
modified_files: []
priority: high
ordinal: 1000
dedup_key: 'plan-E3'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Umbrella for phase 3: Alertmanager-style routes → receivers (email, webhook, alertmanager), grouping/repeat, minijinja templates, alerts page, test-send, send history.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Mock SMTP/HTTP tests assert payloads
- [x] #2 A transition fires once, resolves once, repeats on schedule

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Closed: children TASK-0035..0041 all Done. AC #1: mock HTTP and SMTP payloads asserted in tests/e2e/alerting.rs plus webhook/alertmanager/email unit tests in crates/notify. AC #2: fires once and resolves once (e2e a_monitor_down_and_back_notifies_each_receiver_once_each_way, alert tests), repeats on schedule (crates/notify/src/dispatch/tests.rs repeats_on_schedule_while_firing). Alerts page, receivers page and test sends wired into the binary on feat/alerts-page.
<!-- SECTION:NOTES:END -->
