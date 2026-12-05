---
id: TASK-0210
title: 'SEC-21: HttpUrl rejection message echoes the whole URL, credentials and token included'
status: To Do
assignee: []
created_date: '2026-12-04 23:48'
updated_date: '2026-12-05 10:16'
labels:
  - code-review-rust
  - sec
dependencies: []
parent_task_id: 'TASK-0226'
modified_files:
  - crates/notify/src/receiver.rs
priority: low
ordinal: 1000
dedup_key: 'SEC-21:crates/notify/src/receiver.rs:TryFrom<String> for HttpUrl'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/notify/src/receiver.rs:201`

**What**: `HttpUrl::try_from` returns `invalid URL `{url}`: expected http:// or https:// and a host` (receiver.rs:201) with the full input. The type's own docs say a receiver URL often carries a token in its path, query or `user:pass@`, its `Debug` prints only scheme and host, and the sibling `base_url` check (receiver.rs:207-217) deliberately keeps the URL out of its message. A URL such as `https://bot:hunter2@/hook` or one with a stray space is rejected with the secret in the error text (the test at receiver.rs:313 exercises exactly that input).

**Why it matters**: The message becomes the serde error for the config, which is printed at startup and logged on reload (`tracing::error!(error = %e, "receivers not reloaded...")` in src/app/alerting.rs:299), so a mistyped webhook URL writes its token or password to stderr and logs. Any future caller of the public `TryFrom<String>` (a web form, an API) would return it to the user.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 The error produced for an invalid receiver URL contains no userinfo, path, query or fragment of the input (at most the scheme and host, as `Debug` does)
- [ ] #2 A test rejects a URL carrying `user:pass@`, a path token and a query secret and asserts none of them appears in the error message itself
<!-- AC:END -->
