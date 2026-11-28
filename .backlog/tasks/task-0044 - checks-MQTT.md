---
id: TASK-0044
title: 'checks: MQTT'
status: To Do
assignee: []
created_date: '2026-11-28 20:48'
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
- [ ] #1 testcontainers (mosquitto) test
<!-- AC:END -->
