---
id: TASK-0101
title: 'CL-3: --check-config passes configurations that startup then refuses (log filter, SMTP password)'
status: Done
assignee: []
created_date: '2026-12-01 19:49'
updated_date: '2026-12-01 22:38'
labels:
  - code-review-rust
  - cognitive-load
dependencies: []
parent_task_id: 'TASK-0153'
modified_files:
  - src/main.rs
  - src/config.rs
  - src/app/alerting.rs
priority: medium
ordinal: 1000
dedup_key: 'CL-3:src/main.rs:main'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `src/main.rs:32-44`, `src/config.rs:49-50`, `src/app/alerting.rs:226`

**What**: `main` runs `backup::check` before the `--check-config` exit with the comment "so it refuses what startup would refuse", but two other startup preconditions are checked only afterwards. `Settings::log` is a plain `String` turned into an `EnvFilter` at `src/main.rs:40`, after the early return at `src/main.rs:36-39`; and the mailer is built (reading the SMTP password's environment variable) only in `Alerts::start` (`src/app/alerting.rs:226`). `valycheck --check-config --log 'valycheck=nope'` prints the summary and exits 0; the same flags without `--check-config` fail. `Settings::base_url` is likewise an unvalidated `Option<String>` used to build notification links.

**Why it matters**: `--check-config` is the pre-deploy gate (the deb packaging and README use it); a pass that startup contradicts defeats it. AGENTS.md states configuration is parsed into types once, at the edge.

<!-- scan confidence: candidates to inspect -->
Confirm which EnvFilter directives `try_new` rejects before writing the test.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 --log is parsed into its filter type by clap (a value_parser), so an invalid filter fails argument parsing and --check-config
- [x] #2 --check-config reports an [smtp] table whose password variable is unset, or the summary states that it was not checked
- [x] #3 tests/cli.rs covers an invalid --log under --check-config

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.01; parent link cleared at triage so the finding can join a wave.

The --log flag is a config::LogFilter parsed by clap through FromStr (EnvFilter::try_new), so an invalid filter fails argument parsing and --check-config. The text is kept and turned into an EnvFilter at subscriber init because EnvFilter is not Clone and Settings is. main builds the Mailer (reading password_env) before the --check-config exit, so an unset variable fails it. tests/cli.rs covers both (an_invalid_log_filter_fails_check_config, an_unset_smtp_password_variable_fails_check_config).

<!-- SECTION:NOTES:END -->
