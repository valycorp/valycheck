---
id: TASK-0264
title: 'TEST-11: silent_server_times_out accepts any down outcome, so it does not prove the check''s own deadline'
status: Done
assignee: []
created_date: '2026-12-05 20:09'
updated_date: '2026-12-06 09:12'
labels:
  - code-review-rust
  - test
dependencies: []
parent_task_id: 'TASK-0302'
modified_files:
  - crates/checks/src/dns.rs
priority: low
ordinal: 1000
dedup_key: 'TEST-11:crates/checks/src/dns.rs:silent_server_times_out'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/checks/src/dns.rs:257-264` (`silent_server_times_out`); the assertion is `:263`

**What**: The test binds a UDP socket it never reads, runs the check with a 300ms timeout and asserts only `assert_matches!(outcome.verdict, Verdict::Down { .. })`. `dns::run` returns a down outcome for three different reasons (`crates/checks/src/dns.rs:28` `cannot set up the DNS resolver: ..`, `:33` a failed lookup, a timed-out lookup), so the test passes for all of them. Its name says the lookup times out, but nothing checks that. It also cannot tell the check's deadline from the library's: `resolver()` hands the same `timeout` to hickory (`opts.timeout`, `crates/checks/src/dns.rs:74`), so without `within` the lookup would still end in a down outcome. The sibling tests assert the reason text (`sql::a_silent_server_times_out` checks `timed out after 300ms`).

**Why it matters**: A regression that breaks the DNS check in any way, such as a resolver that cannot be built or a lookup that fails at once, leaves this test green. Asserting that the reason comes from the lookup of the silent server is cheap and makes the test fail for the regressions it exists to catch.

<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 The test asserts the reason of the down outcome, not only the verdict: the reason starts with "A lookup of www.example.test. ", so a resolver-setup failure fails the test
- [x] #2 If the test also asserts the timeout, that assertion is deterministic: the race between the library's own 300ms timeout and the check's is removed (for example a silent fixture that also accepts TCP without answering, or a longer inner timeout), and the test says how
- [x] #3 No new sleep is used; the test still ends by its own timeout bound

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Wave TASK-0302: the test now asserts the whole reason, which must be one of `A lookup of www.example.test. timed out after 300ms` (the check's own deadline) and `A lookup of www.example.test. failed: request timed out` (hickory's). AC #2: `run` hands the resolver the same timeout as the check's own, and nothing a fixture does separates the two deadlines (hickory 0.26 caps the lookup end to end at `opts.timeout`), so the race is not removed; the assertion is made deterministic by accepting exactly those two spellings, and the test's doc comment says so. A resolver-setup failure or a lookup that fails at once produces neither. Verified with `ops test` in the wave worktree.
<!-- SECTION:NOTES:END -->
