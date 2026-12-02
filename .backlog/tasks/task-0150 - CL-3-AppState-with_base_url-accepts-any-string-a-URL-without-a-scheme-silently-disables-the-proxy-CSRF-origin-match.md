---
id: TASK-0150
title: 'CL-3: AppState::with_base_url accepts any string; a URL without a scheme silently disables the proxy CSRF origin match'
status: Done
assignee: []
created_date: '2026-12-01 19:50'
updated_date: '2026-12-01 22:22'
labels:
  - code-review-rust
  - structure
dependencies: []
parent_task_id: 'TASK-0161'
modified_files:
  - crates/web/src/lib.rs
  - crates/web/src/auth.rs
priority: low
ordinal: 1000
dedup_key: 'CL-3:crates/web/src/lib.rs:AppState::with_base_url'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/web/src/lib.rs:149-153` (`with_base_url(&str)`), read by `crates/web/src/auth.rs:167-183` (`is_base_origin`, `origin_of`) and `crates/web/src/manage.rs:151-158` (`push_url`)

**What**: `with_base_url` only trims trailing slashes. The binary passes `VALYCHECK_BASE_URL` through as an unvalidated `String` (`src/config.rs:53`, `src/app.rs:176-177`). `origin_of` returns `None` for a value with no `scheme://authority`, so with `status.example.com` or a typo every form post behind the proxy is refused with 403 and nothing says why; push URLs are rendered as `status.example.com/push/…`. The requirement "an absolute http(s) URL" exists only in a doc comment.

**Why it matters**: A misconfiguration surfaces as an unexplained CSRF failure at runtime instead of an error at startup.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 `with_base_url` takes a validated type (or returns `Result`), rejecting values that are not `http`/`https` URLs with an authority, so the binary fails at startup with a message naming `VALYCHECK_BASE_URL`
- [x] #2 The parsed origin is computed once and stored, and `is_base_origin` compares against it

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.06; parent link cleared at triage so the finding can join a wave.

New public BaseUrl type (crates/web/src/base_url.rs) with FromStr: it requires an http/https scheme and a non-empty authority, and rejects userinfo, query, fragment and whitespace. The error names VALYCHECK_BASE_URL. Settings::base_url is Option<BaseUrl>, so clap refuses bad values at startup (cli test invalid_env_value_fails_startup). The origin is computed once in the parse; is_base_origin compares with it.

<!-- SECTION:NOTES:END -->
