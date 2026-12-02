---
id: TASK-0167
title: 'ERR-2: insert_monitor and update_monitor report a name collision as a raw database error'
status: Done
assignee: []
created_date: '2026-12-01 22:33'
updated_date: '2026-12-02 20:03'
labels:
  - code-review-rust
  - idioms
dependencies: []
parent_task_id: 'TASK-0174'
modified_files:
  - crates/store/src/monitors.rs
  - crates/store/src/error.rs
  - crates/web/src/manage.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/store/src/monitors.rs:59-104` (`insert_monitor`, `update_monitor`)

**What**: Both methods let a UNIQUE violation on `monitors.name` surface as `Error::Db(sqlx::Error)`, while `upsert_file_monitor` already maps the same violation to `Error::NameTaken`. Their docs say "when a monitor with the same id or name exists" without naming a variant. The web (`crates/web/src/manage.rs` `store_failed`) works around it by re-running its own name check after any store failure to tell a lost race from a real fault.

**Why it matters**: Callers cannot match the collision as a variant (ERR-2), and every caller needs the same re-query workaround to tell a name clash from a database fault.

**Origin**: discovered during TASK-0162 while fixing TASK-0128.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 insert_monitor and update_monitor return Error::NameTaken for a unique violation on the name, documented in their # Errors sections
- [x] #2 manage::store_failed matches Error::NameTaken instead of re-querying the monitors

<!-- AC:END -->
