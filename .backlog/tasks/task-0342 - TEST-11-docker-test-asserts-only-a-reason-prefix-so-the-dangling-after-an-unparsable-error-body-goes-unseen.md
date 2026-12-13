---
id: TASK-0342
title: 'TEST-11: docker test asserts only a reason prefix, so the dangling ": " after an unparsable error body goes unseen'
status: Done
assignee: []
created_date: '2026-12-12 17:27'
updated_date: '2026-12-12 23:29'
labels:
  - code-review-rust
  - test-quality
dependencies: []
parent_task_id: 'TASK-0361'
modified_files:
  - crates/checks/src/docker.rs
priority: low
ordinal: 1000
dedup_key: 'TEST-11:crates/checks/src/docker.rs:an_api_error_or_garbage_is_down'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/checks/src/docker.rs:336-343` (test `an_api_error_or_garbage_is_down`), production code at `crates/checks/src/docker.rs:157-163` (`failure`)

**What**: The test checks a 500 answer with a non-JSON body using `reason(&outcome).starts_with("Docker answered 500")`. The full reason `failure` builds in that case is `Docker answered 500 Internal Server Error for web: ` with nothing after the colon: when the body is not Docker's `{"message": ...}`, `message` is the empty string and both arms still format `...: {message}`. The same holds for a 404 without a JSON body (`no container web: `), which is what a reverse proxy in front of the daemon answers.

The prefix assertion passes either way, so the test neither documents nor catches the dangling separator.

**Why it matters**: TEST-11 asks for the specific value; here the loose assertion hides a malformed, user-facing down reason on exactly the path the test is named for.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 The test asserts the whole reason for a non-JSON error body, for a 5xx and for a 404
- [x] #2 failure() omits the ": " separator when the daemon gave no message
- [x] #3 The reason with a message is unchanged (no container web: No such container: web)

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0327.02; parent link cleared at triage so the wave can own it.

docker::failure omits ": " when the error body carries no (or an empty) message. an_api_error_or_garbage_is_down asserts the whole reason for a non-JSON 500 and 404; a_missing_container_is_down_with_dockers_message still asserts "no container web: No such container: web".

<!-- SECTION:NOTES:END -->
