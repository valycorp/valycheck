---
id: TASK-0060
title: 'checks: TLS for Redis (rediss://)'
status: Done
assignee: []
created_date: '2026-11-30 21:02'
updated_date: '2026-11-30 21:11'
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
- [x] #1 Fixture or redis TLS container test: verify, insecure, expiry recorded

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
rediss:// with tls = verify|insecure and certificate expiry; shared TLS plumbing moved from smtp.rs to crates/checks/src/tls.rs. Fixture tests in crates/checks/src/redis.rs (insecure up + expiry, failed AUTH keeps expiry, verify rejects self-signed) and e2e database_monitors (rediss-up, rediss-verified).
<!-- SECTION:NOTES:END -->
