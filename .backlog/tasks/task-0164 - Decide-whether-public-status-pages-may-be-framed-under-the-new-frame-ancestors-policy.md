---
id: TASK-0164
title: 'Decide whether public status pages may be framed under the new frame-ancestors policy'
status: Done
assignee: []
created_date: '2026-12-01 22:22'
updated_date: '2026-12-02 20:24'
labels:
  - code-review-rust
  - security
dependencies: []
parent_task_id: 'TASK-0180'
modified_files:
  - crates/web/src/lib.rs
  - crates/web/src/status.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/web/src/lib.rs` (`CONTENT_SECURITY_POLICY`, `security_headers`)

**What**: Every response now carries `frame-ancestors 'none'`, including the public status pages under `/status/<slug>`. A status page embedded in an iframe on another site (a common use of public status pages) is now refused by browsers. Whether status pages should be embeddable (a per-page `frame-ancestors` allowlist, or `*` for `/status/*` only) has not been decided.

**Why it matters**: A deployment that embedded a status page loses it silently after upgrading, while the admin pages must stay unframeable.

**Origin**: discovered during TASK-0161 while fixing TASK-0143.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Status pages either stay unframeable with that recorded in plans/PLAN.md, or get a documented frame-ancestors setting that leaves the admin pages at none

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Decision (user, 2026-12-02): status pages stay unframeable. Keep frame-ancestors 'none' on every page, /status/* included, and record the decision and its reason in plans/PLAN.md (the AC's first option).

Kept frame-ancestors none on every page, /status/* included; recorded in plans/PLAN.md (2026-12-02 decision) and noted at CONTENT_SECURITY_POLICY in crates/web/src/lib.rs. No setting added.

<!-- SECTION:NOTES:END -->
