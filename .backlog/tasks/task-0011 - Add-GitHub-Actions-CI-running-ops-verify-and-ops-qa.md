---
id: TASK-0011
title: 'Add GitHub Actions CI running ops verify and ops qa'
status: Done
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-28 22:02'
labels:
  - phase-0
  - ci
dependencies:
  - TASK-0009
parent_task_id: 'TASK-0001'
modified_files:
  - .github/workflows/ci.yml
priority: high
ordinal: 1000
dedup_key: 'plan-p0-ci'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Workflow installs the toolchain via mise and runs `ops verify` + `ops qa` on PRs and main. Actions pinned to full SHAs, no `secrets: inherit` (must pass `ops lint-actions`). Cache cargo/sccache.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 CI workflow runs ops verify + ops qa
- [x] #2 `ops lint-actions` passes

<!-- AC:END -->
