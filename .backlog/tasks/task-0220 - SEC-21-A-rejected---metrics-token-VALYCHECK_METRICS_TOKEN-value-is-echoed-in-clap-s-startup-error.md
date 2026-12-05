---
id: TASK-0220
title: 'SEC-21: A rejected --metrics-token / VALYCHECK_METRICS_TOKEN value is echoed in clap''s startup error'
status: Done
assignee: []
created_date: '2026-12-04 23:48'
updated_date: '2026-12-05 10:23'
labels:
  - code-review-rust
  - sec
dependencies: []
parent_task_id: 'TASK-0225'
modified_files:
  - src/config.rs
priority: medium
ordinal: 1000
dedup_key: 'SEC-21:src/config.rs:Secret'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `src/config.rs:80-81, src/config.rs:137-149`

**What**: `Settings::metrics_token` is an `Option<Secret>` parsed through clap's default `FromStr` value parser (`impl FromStr for Secret`, config.rs:137). When `from_str` rejects the value (empty, or containing whitespace such as a trailing space or newline from an env file), clap formats the failure as `invalid value '<the token>' for '--metrics-token <METRICS_TOKEN>': must not contain whitespace`, so the token itself goes to stderr. `hide_env_values = true` only hides it in `--help`. The same file already guards against exactly this for `--database-url` with the hand-written `PostgresUrlParser` (config.rs:157-180), whose doc comment says clap's own message would repeat the value; `Secret` has no such parser. The only test of the rejection (src/config/tests.rs:121-123) asserts `is_err()` and never checks the message.

**Why it matters**: A mistyped or badly quoted metrics token is, minus the stray whitespace, usually the real bearer token. Startup errors land in the service manager's journal or container logs, which are read by more people and shipped to more places than the environment the secret was set in, so the `/metrics` credential leaks through the one path that was meant to keep it out of output.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 An invalid `--metrics-token` or `VALYCHECK_METRICS_TOKEN` value fails argument parsing with a message that names the flag and the reason but does not contain the value (a `TypedValueParser` like `PostgresUrlParser`, or one shared redacting parser for both)
- [x] #2 A test asserts that the clap error text for a rejected token (for example `a b`) does not contain the token

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Added SecretParser (TypedValueParser) on --metrics-token; error names the flag and reason only. Test config::tests::a_rejected_metrics_token_is_not_repeated_in_the_error.
<!-- SECTION:NOTES:END -->
