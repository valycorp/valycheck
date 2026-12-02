---
id: TASK-0186
title: 'SEC-11: Check rules accept an empty or one-character push token from valycheck.toml'
status: Done
assignee: []
created_date: '2026-12-02 21:45'
updated_date: '2026-12-02 22:31'
labels:
  - code-review-rust
  - security
dependencies: []
parent_task_id: 'TASK-0192'
modified_files:
  - crates/core/src/check.rs
priority: low
ordinal: 1000
dedup_key: 'SEC-11:crates/core/src/check.rs:Check::check_rules'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/core/src/check.rs:104-122` (`Check::check_rules`, the `_ => Ok(())` arm covers `Check::Push`)

**What**: `check_rules` validates database, Redis, SMTP, MQTT and WebSocket checks, but a `push = { token = "..." }` check passes with any token, including `""` or `"a"`. Tokens created in the UI are generated (crates/web/src/manage/form.rs), so only file-declared monitors are affected; `src/config.rs:328` relies on `check_rules` as the file's validation gate.

**Why it matters**: The push token is the only credential on the public push route. A short token can be guessed, which lets a stranger report the monitor up and hide an outage. Rejecting weak tokens at config load turns that into a clear error message.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Check::check_rules rejects a push token that is empty or shorter than a documented minimum length, with a sentence naming the rule
- [x] #2 The error does not echo the token itself
- [x] #3 A test covers an empty token, a too-short token and an accepted token

<!-- AC:END -->
