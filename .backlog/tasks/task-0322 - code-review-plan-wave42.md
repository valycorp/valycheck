---
id: TASK-0322
title: 'code-review-plan-wave42'
status: Done
assignee: []
created_date: '2026-12-06 15:05'
updated_date: '2026-12-06 15:19'
labels:
  - code-review-wave
dependencies:
  - TASK-0312
  - TASK-0314
modified_files:
  - crates/notify/src/dispatch.rs
  - crates/store/src/test_support.rs
  - crates/store/migrations/0003_auth.sql
  - crates/store/migrations/0004_alerts.sql
  - crates/store/migrations/0007_maintenance.sql
  - crates/store/migrations/0008_totp.sql
  - crates/store/migrations/0009_api_tokens.sql
  - crates/store/migrations-postgres/0003_auth.sql
  - crates/store/migrations-postgres/0004_alerts.sql
  - crates/store/migrations-postgres/0007_maintenance.sql
  - crates/store/migrations-postgres/0008_totp.sql
  - crates/store/migrations-postgres/0009_api_tokens.sql
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
code-review-plan-wave42
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->

<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
Test-coverage gaps left by earlier waves: unreachable Clock::instant fallbacks (0312) and schema CHECK constraints no test reaches since the Rust-side validation (0314).
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Overlaps: none

Branch: code-review/TASK-0322
Worktree: /Users/rsvaleri/projects/.wave-TASK-0322

<!-- SECTION:NOTES:END -->
