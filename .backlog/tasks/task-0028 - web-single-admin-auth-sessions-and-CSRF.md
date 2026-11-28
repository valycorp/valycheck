---
id: TASK-0028
title: 'web: single-admin auth, sessions and CSRF'
status: To Do
assignee: []
created_date: '2026-11-28 20:48'
labels:
  - phase-2
  - web
  - auth
dependencies:
  - TASK-0024
  - TASK-0020
parent_task_id: 'TASK-0003'
modified_files:
  - crates/web/src/auth.rs
priority: high
ordinal: 1000
dedup_key: 'plan-p2-auth'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
argon2id password; first-run setup decided here (recommended: `valycheck admin set-password` CLI subcommand + a one-time setup page only when no admin exists). tower-sessions on SQLite (same file), secure cookie, login/logout, rate-limit login attempts. CSRF: SameSite=Strict + require `HX-Request` (or Origin check) on mutating requests. Auth middleware guards everything except /push, /healthz, /metrics* (metrics auth: decide, default open on localhost bind), and public status pages.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Handler tests: unauthenticated redirect, login ok/fail, logout
- [ ] #2 Mutating request without HX-Request/Origin is rejected
<!-- AC:END -->
