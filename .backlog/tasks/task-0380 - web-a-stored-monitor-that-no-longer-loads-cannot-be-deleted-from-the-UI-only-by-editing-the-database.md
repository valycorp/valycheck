---
id: TASK-0380
title: 'web: a stored monitor that no longer loads cannot be deleted from the UI, only by editing the database'
status: Done
assignee: []
created_date: '2026-12-13 00:09'
updated_date: '2026-12-13 00:17'
labels:
  - code-review-rust
  - error-handling
dependencies: []
parent_task_id: 'TASK-0383'
modified_files:
  - crates/web/src/manage.rs
  - crates/web/src/list.rs
  - crates/web/src/views/monitors.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/web/src/manage.rs:355` (`delete` loads the monitor before deleting it), `crates/web/src/list.rs` (the unloadable-monitors flash)

**What**: TASK-0368 made the monitor list name every stored monitor that no longer loads (Store::unloadable_monitors), telling the user to fix or delete its row in the database. The UI itself offers no way out: `POST /monitors/{id}/delete` calls `load`, which fails with Error::Corrupt and answers 500, so the only fix is hand-editing SQLite or Postgres.

**Why it matters**: a user who upgrades and sees a monitor that stopped running cannot remove or recreate it from the UI they created it in.

**Origin**: discovered during TASK-0375 while fixing TASK-0368.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 A UI monitor listed as unloadable can be deleted from the monitor list (or its delete route works without decoding the row), and a test covers it

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Delete reads only the monitor's source column (Store::monitor_from_file), so POST /monitors/{id}/delete works for a row that no longer decodes. Store::unloadable_monitors now returns UnloadableMonitor { id, error }, and the monitor list renders a 'Monitors that no longer load' section with a Delete button per id; the flash says to delete and re-add, or fix the row. Tests: web manage::tests::a_monitor_that_no_longer_loads_can_be_deleted_from_the_list (corrupts a UI monitor via raw SQL, finds the delete form on GET /, deletes it), store a_rule_breaking_row_does_not_hide_the_others (monitor_from_file + delete on a corrupt row), list::tests::unloadable_monitors_are_named_in_an_error_flash (delete form rendered).
<!-- SECTION:NOTES:END -->
