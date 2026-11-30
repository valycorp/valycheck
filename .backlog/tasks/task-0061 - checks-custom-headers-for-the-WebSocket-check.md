---
id: TASK-0061
title: 'checks: custom headers for the WebSocket check'
status: To Do
assignee: []
created_date: '2026-11-30 21:02'
labels:
  - checks
dependencies: []
parent_task_id: 'TASK-0008'
modified_files: []
priority: medium
ordinal: 1000
dedup_key: 'gap-ws-headers'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Optional `headers` on the WebSocket check sent with the upgrade request (as the HTTP check takes them), values kept out of Debug and logs, editable in the monitor form.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Fixture test that the server sees the headers; form round trip
<!-- AC:END -->
