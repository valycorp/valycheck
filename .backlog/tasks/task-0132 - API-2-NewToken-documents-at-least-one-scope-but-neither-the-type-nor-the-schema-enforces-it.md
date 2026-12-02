---
id: TASK-0132
title: 'API-2: NewToken documents "at least one" scope, but neither the type nor the schema enforces it'
status: Done
assignee: []
created_date: '2026-12-01 19:50'
updated_date: '2026-12-01 22:33'
labels:
  - code-review-rust
  - structure
dependencies: []
parent_task_id: 'TASK-0159'
modified_files:
  - crates/store/src/tokens.rs
priority: low
ordinal: 1000
dedup_key: 'API-2:crates/store/src/tokens.rs:NewToken'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/store/src/tokens.rs:73-74` (`pub scopes: Vec<Scope>`, "What it may be used for; at least one."), `crates/store/src/tokens.rs:147` (`insert_token`)

**What**: The field is public, `insert_token` serialises whatever it is given, and the `api_tokens.scopes` CHECK in both migration sets only requires a JSON array, so `[]` is stored. The `# Errors` section of `insert_token` lists blank names and bad hashes but not empty scopes. The name and hash invariants on the same struct are enforced by the schema; this one is enforced nowhere in the crate.

**Why it matters**: A documented invariant that only callers uphold is the implicit assumption CL-3 and API-2 warn about. A token with no scopes authenticates but allows nothing, and code reading `ApiToken.scopes` may come to rely on it being non-empty.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Either the invariant is enforced (constructor or check in `insert_token` returning a typed error, with a test) or the "at least one" claim is removed from the docs
- [x] #2 `insert_token`'s `# Errors` section matches what is enforced

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.05; parent link cleared at triage so the finding can join a wave.

insert_token returns the new Error::NoScopes for an empty scope list (tested in the_table_checks_refuse_bad_tokens); its # Errors section and the NewToken.scopes doc say so.

<!-- SECTION:NOTES:END -->
