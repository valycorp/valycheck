---
id: TASK-0199
title: 'SEC-33: DNS down reason quotes the whole answer set with no size cap'
status: To Do
assignee: []
created_date: '2026-12-04 23:48'
updated_date: '2026-12-05 10:16'
labels:
  - code-review-rust
  - sec
dependencies: []
parent_task_id: 'TASK-0230'
modified_files:
  - crates/checks/src/dns.rs
priority: low
ordinal: 1000
dedup_key: 'SEC-33:crates/checks/src/dns.rs:failure'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/checks/src/dns.rs:95`

**What**: When an expected value is missing, `failure` builds the reason as `"{record} answer for {name} ({}) lacks {}"` with `answers.join(", ")`: every record the server returned, rendered in full. The answer is server-controlled and, after the UDP-to-TCP fallback the resolver is configured with, can be tens of kilobytes (many or long TXT records). Every other check in the crate caps the server text it quotes (`docker::MAX_MESSAGE` 256 bytes, `websocket::MAX_SHOWN` 100 chars, `smtp::MAX_LINE` / `redis::MAX_REPLY` 1024 bytes); this one does not, and nothing downstream truncates a reason.

**Why it matters**: The reason is stored with each check result and sent in notifications. A resolver or zone that answers with a large record set turns every run of a failing check into a multi-kilobyte row and alert body, on the monitor's interval, with the size chosen by the remote server rather than by valycheck.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 The answers quoted in the DNS down reason are cut to a named maximum (count and/or bytes, at a character boundary), marked as cut when they are
- [ ] #2 A test with an answer set larger than the cap asserts the reason's length is bounded and still names the missing expected values
<!-- AC:END -->
