---
id: TASK-0273
title: 'ARCH-8: lib.rs holds five private helpers, among them certificate code only two modules use'
status: Done
assignee: []
created_date: '2026-12-05 20:11'
updated_date: '2026-12-05 20:45'
labels:
  - code-review-rust
  - architecture
dependencies: []
parent_task_id: 'TASK-0301'
modified_files:
  - crates/checks/src/lib.rs
  - crates/checks/src/tls.rs
  - crates/checks/src/http.rs
priority: low
ordinal: 1000
dedup_key: 'ARCH-8:crates/checks/src/lib.rs:lib'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/checks/src/lib.rs:70-116`: `not_after` (`:70`), `up` (`:77`), `down` (`:82`), `within` (`:94`), `finish` (`:110`)

**What**: `lib.rs` holds five private helpers under `run`: four that turn work into an `Outcome` and `not_after`, which parses a certificate's expiry. The rule of thumb for a crate root is "small central types only", with three or more helper functions as the point to extract to a dedicated module; this is five.

**Context for triage**: TASK-0068 put `finish` and `within` here on purpose, "beside `up`/`down`", when it moved the timeout helper out of `sql.rs`; at that point the root had two helpers. The file is still short (117 lines before the tests) and all five are the crate's shared vocabulary, so this may reasonably be closed as a deliberate exception. It is filed because the count is what the rule measures.

**Why it matters**: `not_after` is not shared vocabulary: it is certificate code used by `tls::expiry` and by the HTTP check, and it sits in the root only because both import from there. It belongs with the TLS concern in `tls.rs`. The four outcome helpers would read the same in a small `outcome.rs`, and would leave `lib.rs` with the dispatch and its docs.

**Fix**: move `not_after` to `crates/checks/src/tls.rs` and import it from there in `http.rs`; optionally move `up`, `down`, `within` and `finish` to their own module. No behaviour changes.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 `not_after` lives in `crates/checks/src/tls.rs` (or another TLS-concern module) and `http.rs` imports it from there; `lib.rs` no longer defines it
- [x] #2 `lib.rs` holds at most two private helpers, or carries a short comment saying why the outcome helpers stay in the root
- [x] #3 The existing expiry tests (`rediss_follows_the_tls_policy_and_records_the_expiry`, `mqtts_keeps_the_certificate_expiry_when_the_broker_refuses`, `wss_reports_the_certificate_and_follows_the_tls_policy`) pass with unchanged expectations

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Fixed in TASK-0301: not_after moved verbatim from lib.rs to tls.rs as pub(crate), http.rs imports it as crate::tls::not_after, and lib.rs no longer imports jiff or x509-cert. For the four outcome helpers the task's second option was taken: lib.rs carries a short comment saying why they stay in the root (shared vocabulary, four short functions), which keeps the many use crate::{down, up, within} sites outside this wave's file scope untouched. The expiry tests are untouched and pass.
<!-- SECTION:NOTES:END -->
