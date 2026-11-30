---
id: TASK-0005
title: 'Phase 4: More check kinds'
status: Done
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-30 19:55'
labels:
  - phase-4
  - epic
dependencies: []
modified_files: []
priority: medium
ordinal: 1000
dedup_key: 'plan-E4'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Umbrella for phase 4: docker, postgres/mysql/redis, mqtt, websocket, smtp, snmp. Ordered by demand; every child is independent of the others and can run in parallel.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Each kind has fixture or testcontainers tests
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Closed: children TASK-0042..0047 all Done. AC #1: Docker against a mock Engine API on a Unix socket; Postgres and MySQL against testcontainers (ignored, run by ops qa), Redis against a RESP fixture; MQTT against an in-process broker fixture plus an eclipse-mosquitto container test; WebSocket against an axum fixture; SMTP against plain, STARTTLS and implicit-TLS fixture servers; SNMP against a UDP v2c agent fixture. Each kind also has an e2e test in tests/e2e/kinds.rs.
<!-- SECTION:NOTES:END -->
