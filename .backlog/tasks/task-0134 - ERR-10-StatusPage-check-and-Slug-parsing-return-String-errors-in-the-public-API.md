---
id: TASK-0134
title: 'ERR-10: StatusPage::check and Slug parsing return String errors in the public API'
status: Done
assignee: []
created_date: '2026-12-01 19:50'
updated_date: '2026-12-01 22:32'
labels:
  - code-review-rust
  - idioms
dependencies: []
parent_task_id: 'TASK-0162'
modified_files:
  - crates/web/src/status.rs
priority: low
ordinal: 1000
dedup_key: 'ERR-10:crates/web/src/status.rs:StatusPage'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/web/src/status.rs:68` (`pub fn check(&self) -> Result<(), String>`), `:98-116` (`impl FromStr for Slug { type Err = String }`), `:118-124` (`impl TryFrom<String> for Slug { type Error = String }`); same shape in `crates/web/src/auth.rs:280` (`pub fn check_credentials(..) -> Result<(), &'static str>`)

**What**: These are public items the binary calls (`src/config.rs`, `src/admin.rs`), and their error type is a bare string, so a caller can only print it; it cannot tell an empty title from a reserved-label matcher, or a short password from a long username.

**Why it matters**: ERR-10: stringly errors cannot be matched, carry no `source`, and make the messages part of the API contract.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 `Slug` parsing, `StatusPage::check` and `check_credentials` return small error enums (or structs) implementing `std::error::Error` and `Display`, with the current wording kept in `Display`
- [x] #2 The `# Errors` sections name the variants

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.06; parent link cleared at triage so the finding can join a wave.

Added InvalidSlug, InvalidStatusPage and InvalidCredentials (Display keeps the wording, std::error::Error), re-exported at the crate root. Binary callers (src/config.rs, src/admin.rs) compile unchanged.

<!-- SECTION:NOTES:END -->
