---
id: TASK-0048
title: 'web: public status pages'
status: To Do
assignee: []
created_date: '2026-11-28 20:48'
labels:
  - phase-5
  - web
  - public
dependencies:
  - TASK-0029
  - TASK-0030
  - TASK-0021
parent_task_id: 'TASK-0006'
modified_files: []
priority: medium
ordinal: 1000
dedup_key: 'plan-p5-status'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Unauthenticated status pages selecting monitors by label matchers (reuse notify matchers if available, else a small core matcher), uptime bars per monitor, overall state, optional custom title/description. Define in TOML and/or UI. Leak no internal URLs/hosts.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 insta snapshot of rendered page
- [ ] #2 Only selected monitors are exposed (test)
<!-- AC:END -->
