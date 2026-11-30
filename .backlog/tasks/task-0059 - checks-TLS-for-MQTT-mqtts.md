---
id: TASK-0059
title: 'checks: TLS for MQTT (mqtts://)'
status: Done
assignee: []
created_date: '2026-11-30 21:02'
updated_date: '2026-11-30 21:12'
labels:
  - checks
  - tls
dependencies: []
parent_task_id: 'TASK-0008'
modified_files: []
priority: medium
ordinal: 1000
dedup_key: 'gap-mqtts'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Accept `mqtts://` (default port 8883) in the MQTT check: TLS with the same verify/insecure policy as HTTP, the certificate expiry recorded, as the WebSocket and SMTP checks do.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Fixture or mosquitto TLS test: verify, insecure, expiry recorded

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
mqtts:// with tls = verify|insecure on MqttCheck; certificate expiry recorded (kept on down beats after the handshake). SMTP's TLS plumbing moved to checks::tls and shared with MQTT. Fixture TLS broker unit tests and an e2e mqtts pair.
<!-- SECTION:NOTES:END -->
