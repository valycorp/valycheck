---
id: TASK-0060
title: 'checks: TLS for Redis (rediss://)'
status: To Do
assignee: []
created_date: '2026-11-30 21:02'
labels:
  - checks
  - tls
dependencies: []
parent_task_id: 'TASK-0008'
modified_files: []
priority: medium
ordinal: 1000
dedup_key: 'gap-rediss'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Accept `rediss://` in the Redis check: TLS with a verify/insecure policy, the certificate expiry recorded, as the WebSocket and SMTP checks do.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Fixture or redis TLS container test: verify, insecure, expiry recorded
<!-- AC:END -->
