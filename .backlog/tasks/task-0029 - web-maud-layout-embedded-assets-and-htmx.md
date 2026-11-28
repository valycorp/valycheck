---
id: TASK-0029
title: 'web: maud layout, embedded assets and htmx'
status: To Do
assignee: []
created_date: '2026-11-28 20:48'
labels:
  - phase-2
  - web
  - ui
dependencies:
  - TASK-0024
parent_task_id: 'TASK-0003'
modified_files:
  - crates/web/src/views/layout.rs
  - crates/web/assets/
priority: high
ordinal: 1000
dedup_key: 'plan-p2-layout'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Base maud layout (nav, flash messages), one CSS file, vendored htmx.min.js (pinned version, checksum noted), embedded with rust-embed and served with cache headers + ETag. Error pages.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Assets served from the binary with correct content-type and caching
- [ ] #2 Layout snapshot test (insta)
<!-- AC:END -->
