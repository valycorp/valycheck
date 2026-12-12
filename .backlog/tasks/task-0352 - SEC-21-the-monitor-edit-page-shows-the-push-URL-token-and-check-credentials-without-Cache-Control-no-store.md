---
id: TASK-0352
title: 'SEC-21: the monitor edit page shows the push URL token and check credentials without Cache-Control: no-store'
status: Done
assignee: []
created_date: '2026-12-12 17:31'
updated_date: '2026-12-12 23:32'
labels:
  - code-review-rust
  - security
dependencies: []
parent_task_id: 'TASK-0364'
modified_files:
  - crates/web/src/manage.rs
priority: low
ordinal: 1000
dedup_key: 'SEC-21:crates/web/src/manage.rs:edit_page'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/web/src/manage.rs:224` (`edit_page`), `crates/web/src/manage.rs:256` (`update`'s `show_again`)

**What**: `edit_page` renders `MonitorForm::from_monitor`, which fills the form with the check as stored: the full connection URL of Postgres, MySQL, Redis and MQTT checks (`postgres://user:password@...`), HTTP and WebSocket headers (such as `Authorization`), the SNMP community, and for a push monitor the push URL with its token (`push_url`, shown by `views/monitor_form.rs:81`). The token is the only credential of `/push/{token}`. The page is answered as plain `Markup`, cacheable by the browser. `views::no_store` exists for "a page that shows a credential in the clear" and is applied to new API tokens and recovery codes only. The same holds for the 422 that `update` answers through `show_again`.

**Why it matters**: The API module refuses to include a check in its JSON because "its URL may hold a password", and `lib.rs` sets `Referrer-Policy` because "Push URLs, with their tokens, are shown on pages". The edit page is the one place those values are shown, to the admin who must see them, yet a copy stays in the browser's history and back-forward cache after logout. SEC-21 is the nearest rule.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 GET /monitors/{id}/edit and the 422 of POST /monitors/{id}/edit carry Cache-Control: no-store
- [x] #2 A test asserts the header for a push monitor's edit page

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0327.06; parent link cleared at triage so the wave can own it.
<!-- SECTION:NOTES:END -->
