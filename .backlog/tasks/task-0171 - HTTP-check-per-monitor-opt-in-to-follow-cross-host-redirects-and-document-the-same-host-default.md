---
id: TASK-0171
title: 'HTTP check: per-monitor opt-in to follow cross-host redirects, and document the same-host default'
status: To Do
assignee: []
created_date: '2026-12-01 22:40'
updated_date: '2026-12-02 19:53'
labels:
  - code-review-rust
  - api
dependencies: []
parent_task_id: 'TASK-0176'
modified_files:
  - crates/core/src/check/http.rs
  - crates/checks/src/http.rs
  - README.md
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/core/src/check/http.rs:15` (`HttpCheck`), `crates/checks/src/http.rs` (`redirect_policy`)

**What**: TASK-0066 made the HTTP check follow redirects only to the host its URL names (and never https -> http); a redirect elsewhere is not followed and its 3xx response is judged. There is no per-monitor way to opt back in to following a cross-host redirect (for example `http://example.com` -> `https://www.example.com`), nor a user-facing note in README/examples/CHANGELOG that existing monitors relying on such a redirect now report `status 30x not in 2xx`.

**Why it matters**: A monitor that followed a cross-host redirect before this change goes down after upgrading, with only the status reason as a hint. An explicit opt-in (e.g. `follow_redirects = "any-host"` on HttpCheck, surfaced in the config and the dashboard form) would let an admin accept that a named endpoint steers the check, with custom headers stripped on the cross-host hop.

**Origin**: discovered during TASK-0155 while fixing TASK-0066.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 HttpCheck has an opt-in that follows redirects to other hosts, sending none of the check's custom headers on a cross-host hop, tested
- [ ] #2 The same-host redirect default is documented where HTTP checks are described for users
<!-- AC:END -->
