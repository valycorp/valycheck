---
id: TASK-0276
title: 'TEST-6: Docker check''s 1 MiB body cap has no test'
status: To Do
assignee: []
created_date: '2026-12-05 20:12'
updated_date: '2026-12-05 20:30'
labels:
  - code-review-rust
  - test
dependencies: []
parent_task_id: 'TASK-0302'
modified_files:
  - crates/checks/src/docker.rs
priority: low
ordinal: 1000
dedup_key: 'TEST-6:crates/checks/src/docker.rs:get'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/checks/src/docker.rs:111-115` (`get`, `Limited::new(response.into_body(), MAX_BODY)`), the limit at `:30`

**What**: The Docker check caps the response body at 1 MiB and fails the check with `reading the answer: ..` when the daemon sends more. No test sends a body over the cap, so `Error::Body` is never produced: `Mock::new(status, body)` takes any body, and every test serves a body of a few dozen bytes.

**Why it matters**: The cap is what bounds what a daemon (or something else answering on its socket) can make the check read and hold. A regression that drops `Limited`, or sets it from the wrong constant, would leave every current test green. One test with `Mock::new(200, &"x".repeat(MAX_BODY + 10))` asserting a reason that starts with `reading the answer:` pins it.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 A test serves an inspect body larger than `MAX_BODY` from the mock daemon and asserts the check is down with a reason that contains `reading the answer:` (the reason begins with `asking Docker at .. failed:`)

<!-- AC:END -->
