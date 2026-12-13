---
id: TASK-0371
title: 'SEC-21: the 422 of POST /monitors/new shows typed check credentials without Cache-Control: no-store'
status: To Do
assignee: []
created_date: '2026-12-12 23:36'
updated_date: '2026-12-13 00:01'
labels:
  - code-review-rust
  - security
dependencies: []
parent_task_id: 'TASK-0376'
modified_files:
  - crates/web/src/manage.rs
  - crates/web/src/manage/tests.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/web/src/manage.rs:114` (`invalid`), used by `create` for `POST /monitors/new`

**What**: A rejected new-monitor form is answered as a 422 that renders the form again with everything typed: the connection URL of a Postgres, MySQL, Redis or MQTT check (`postgres://user:password@...`), HTTP and WebSocket headers such as `Authorization`, the SNMP community. It is sent without `Cache-Control: no-store`, while the edit page and its 422 now are (TASK-0352).

**Why it matters**: The same credentials the edit page shows stay in the browser's history and back-forward cache after a typo on the new-monitor form. SEC-21.

**Origin**: discovered during TASK-0364 while fixing TASK-0352.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 The 422 of POST /monitors/new carries Cache-Control: no-store
- [ ] #2 A test asserts the header
<!-- AC:END -->
