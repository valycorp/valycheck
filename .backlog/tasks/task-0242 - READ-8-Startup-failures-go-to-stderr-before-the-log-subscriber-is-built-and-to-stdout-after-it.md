---
id: TASK-0242
title: 'READ-8: Startup failures go to stderr before the log subscriber is built and to stdout after it'
status: Done
assignee: []
created_date: '2026-12-05 20:07'
updated_date: '2026-12-06 08:28'
labels:
  - code-review-rust
  - readability
dependencies: []
parent_task_id: 'TASK-0297'
modified_files:
  - src/main.rs
  - tests/cli.rs
priority: low
ordinal: 1000
dedup_key: 'READ-8:src/main.rs:main'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `src/main.rs:49-56` and `src/main.rs:59-63` (`main`, `fail`)

**What**: `fail` prints `valycheck: <error>` to stderr, so a bad config file, a refused backup setting or an unusable SMTP password is reported there. Once `tracing_subscriber::fmt()` is installed (its default writer is stdout), every later startup failure is reported as an `ERROR valycheck stopped error=...` line on stdout: `cannot listen on ...`, `cannot sync the file monitors into the store`, `cannot set up the SIGINT handler`. One kind of failure, two streams, split by where in `main` it happens.

**Why it matters**: `valycheck: cannot ...` on stderr is what a caller reads or scripts against (`valycheck --check-config`, a unit file's start, a shell `||`), and stdout is where the binary prints results (the `--check-config` summary, the `backup` and `admin` messages). An operator who watches stderr to learn why the service did not start misses the listen and store errors. `tests/cli.rs:155` has to concatenate both streams to assert on one of them.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Diagnostics and errors come out on one stream whichever side of the subscriber they occur on: the subscriber writes to stderr (`.with_writer(std::io::stderr)`), and stdout carries only results
- [x] #2 A CLI test asserts that the listen-address failure appears on stderr and not on stdout

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
src/main.rs: the subscriber writes to stderr (`.with_writer(std::io::stderr)`). tests/cli.rs: `a_taken_listen_address_is_named_in_the_startup_error_on_stderr` asserts the listen failure on stderr and an empty stdout, no longer concatenating the streams. The e2e harness already collects both streams.
<!-- SECTION:NOTES:END -->
