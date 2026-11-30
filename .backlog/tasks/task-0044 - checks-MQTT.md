---
id: TASK-0044
title: 'checks: MQTT'
status: Done
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-30 18:28'
labels:
  - phase-4
  - checks
dependencies:
  - TASK-0018
  - TASK-0020
parent_task_id: 'TASK-0005'
modified_files: []
priority: low
ordinal: 1000
dedup_key: 'plan-p4-mqtt'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Connect, optional subscribe-and-expect-message on a topic (rumqttc). Adding a kind touches: core `Check` variant + serde, `checks::run`, form fields in the monitor editor (if p2-crud landed), metrics `kind` label.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 testcontainers (mosquitto) test

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Implemented on feat/checks-mqtt. MQTT 3.1.1 spoken directly (no rumqttc; see PLAN.md Decisions 2026-11-30). Container test mqtt::tests::mosquitto_container (eclipse-mosquitto:2 with password auth, a retained message and wildcard topics) in crates/checks, #[ignore]d so ops test stays Docker-free; ops qa runs it via test-ignored. Unit tests script a broker; e2e mqtt_monitors runs the binary against an in-process fixture broker (up with topic, down, no message, flapping, slow, retries). mqtts:// is not supported yet.
<!-- SECTION:NOTES:END -->
