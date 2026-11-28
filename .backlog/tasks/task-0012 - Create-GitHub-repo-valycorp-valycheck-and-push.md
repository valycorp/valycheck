---
id: TASK-0012
title: 'Create GitHub repo valycorp/valycheck and push'
status: Done
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-28 22:02'
labels:
  - phase-0
  - manual
dependencies:
  - TASK-0009
  - TASK-0010
parent_task_id: 'TASK-0001'
modified_files: []
priority: high
ordinal: 1000
dedup_key: 'plan-p0-repo'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Needs the user (credentials): in ~/projects/my-cloud/terraform/github run `make plan && make apply` (PG_CONN_STR, GITHUB_TOKEN, 1Password). Then `git remote add origin git@github.com:valycorp/valycheck.git` and push main. Set branch protection requiring CI if the terraform does not already.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Repo exists on GitHub
- [x] #2 main is pushed and CI ran green

<!-- AC:END -->
