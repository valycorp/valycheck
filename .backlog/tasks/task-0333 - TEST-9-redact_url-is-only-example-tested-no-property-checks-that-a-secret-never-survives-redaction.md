---
id: TASK-0333
title: 'TEST-9: redact_url is only example-tested; no property checks that a secret never survives redaction'
status: Done
assignee: []
created_date: '2026-12-12 17:26'
updated_date: '2026-12-12 23:33'
labels:
  - code-review-rust
  - test-quality
dependencies: []
parent_task_id: 'TASK-0360'
modified_files:
  - crates/core/src/check/redact.rs
priority: low
ordinal: 1000
dedup_key: 'TEST-9:crates/core/src/check/redact.rs:redact_url'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/core/src/check/redact.rs:56-75` (`redact_url`), tests at `crates/core/src/check/redact.rs:148-252`

**What**: `redact_url` is the whole of the crate's secret redaction for URLs (every check's `Debug` and every rule error goes through it), and it is a hand-written parser over arbitrary text: authority splitting, `@` ambiguity, percent-decoding of query keys, tab and newline stripping. Its tests are about forty hand-picked URLs. The crate already uses `proptest` for `step` and `Rollup` (`step.rs:217`, `rollup.rs:375`), but not here. Earlier findings against this function (TASK-0103, user-only userinfo and non-`password` query keys) were all inputs nobody had thought to enumerate.

**Why it matters**: This is the case TEST-9 names: a parser with a large input space where the edge cases are hard to list by hand, and where a miss leaks a credential into logs and error messages. Two properties are cheap to state: for a generated scheme, user, password, host, path and query, the output never contains the password or the value of a secret-keyed parameter; and for arbitrary strings `redact_url` never panics and returns either `***` or text starting with the input's scheme.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 A proptest generates URLs from parts (scheme, optional user and password, host, path, query pairs with keys drawn from and around SECRET_QUERY_KEYS, fragment) and asserts the password and every secret-keyed value are absent from redact_url output
- [x] #2 A proptest feeds arbitrary strings and asserts redact_url does not panic and returns *** or a string that keeps the scheme
- [x] #3 Any counterexample found is fixed or filed

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0327.03; parent link cleared at triage so the wave can own it.

Added proptest module redact::tests::properties: no_password_or_secret_parameter_survives_redaction (URLs from scheme, optional user/password, host, port, path, query pairs with keys built around SECRET_QUERY_KEYS in mixed case with optional percent-encoded letter, fragment; secrets carry delimiters such as @ / ? % :) and any_text_redacts_to_stars_or_keeps_its_scheme (arbitrary strings and scheme://-shaped strings). Both pass; no counterexample found, so nothing to fix or file.

<!-- SECTION:NOTES:END -->
