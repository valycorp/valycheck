---
id: TASK-0061
title: 'checks: custom headers for the WebSocket check'
status: Done
assignee: []
created_date: '2026-11-30 21:02'
updated_date: '2026-11-30 21:09'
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
- [x] #1 Fixture test that the server sees the headers; form round trip

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Headers on WebSocketCheck (core), sent with the upgrade request through the HTTP check's header_map (checks), handshake-owned headers refused by check_rules, values redacted in Debug, Headers textarea in the WebSocket form. Tests: axum fixture that upgrades only with the Authorization header and echoes the X-Probe and Host it saw; invalid name and value are down without quoting the value; Debug redaction and TOML round trip in core; form round trip and parse errors in web.
<!-- SECTION:NOTES:END -->
