---
id: TASK-0178
title: 'store: persist the repaired legacy JSON pointers instead of repairing them on every load'
status: Done
assignee: []
created_date: '2026-12-02 20:07'
updated_date: '2026-12-02 20:24'
labels:
  - code-review-rust
  - api-design
dependencies: []
parent_task_id: 'TASK-0180'
modified_files:
  - crates/store/src/monitors.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/store/src/monitors.rs` (`decode_check`, `repair_legacy_pointers`)

**What**: TASK-0165 repairs a stored check_json whose JSON pointer predates validation (`status`, `/a~b`) on every read, in memory only. The row keeps the legacy text until the monitor is saved again from the UI, so every load repeats the repair (logged at debug).

**Why it matters**: The legacy form lingers indefinitely in the database, the repair code can never be retired, and an operator never sees that rows were rewritten. A one-off data migration (or a write-back at startup) would make the repair run once and let the read path become strict again.

**Origin**: discovered during TASK-0174 while fixing TASK-0165.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Stored check_json rows with legacy JSON pointers are rewritten once (migration or startup write-back), with the count of repaired monitors reported
- [x] #2 After the rewrite, loading such a row no longer goes through the repair path

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Store::connect/open now run Store::rewrite_legacy_pointers after migrations: each check_json that fails strict parsing only because of a legacy pointer is repaired with JsonPointer::from_legacy and written back (guarded by the old text), and the count is logged at info. decode is strict again (decode_check removed); a legacy row reports Corrupt until rewritten. Tests: legacy_json_pointers_are_rewritten_once (load is Corrupt, rewrite returns 1 then 0, stored text canonical) and opening_the_store_rewrites_legacy_json_pointers (reopen repairs).
<!-- SECTION:NOTES:END -->
