---
id: TASK-0366
title: 'deps: lettre 0.11.24 has five RUSTSEC advisories, so ops deps fails and ops qa stops'
status: Done
assignee: []
created_date: '2026-12-12 23:29'
updated_date: '2026-12-13 00:09'
labels:
  - code-review-rust
  - security
dependencies: []
parent_task_id: 'TASK-0374'
modified_files:
  - Cargo.toml
  - Cargo.lock
priority: high
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `Cargo.toml` (workspace lettre dependency), `Cargo.lock`

**What**: `ops deps` (the first step of `ops qa`) fails with five advisories against the locked lettre 0.11.24: RUSTSEC-2026-0665 (path traversal in FileTransport::read), RUSTSEC-2026-0666 (quadratic line-ending conversion), RUSTSEC-2026-0667 (predictable MIME boundaries on wasm32-unknown), RUSTSEC-2026-0668 (CR/LF in custom header names) and RUSTSEC-2026-0669 (line breaks in SMTP command arguments). lettre 0.11.26 is available as a compatible upgrade.

**Why it matters**: `ops qa` stops at `ops deps`, so the rest of the full gate (tests, ignored container tests, sec, release clippy, msrv) does not run for any change until this is resolved; and the SMTP-related advisories touch the email notifier.

**Origin**: discovered during TASK-0361 while running `ops qa` after fixing TASK-0339 (the sql close change, whose Docker container tests `ops qa` would have run).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 lettre is upgraded to a release with no open advisory (0.11.26 or later) and ops deps passes
- [x] #2 ops qa runs past ops deps, including the ignored container tests

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
lettre 0.11.24 -> 0.11.26 (workspace requirement bumped to 0.11.26; email-encoding 0.4.3 -> 0.4.4 came with it). ops deps then failed on yanked serde/serde_core/serde_derive 1.0.229, so serde was updated to 1.0.230 and its workspace requirement bumped to match; ops deps now passes (advisories: none). AC #2: ops qa now runs past ops deps (release-check, deps, test, test-doc, sec all pass) but stops at release-lint on a pre-existing clippy::large_futures failure in valycheck-store (filed TASK-0378). The remaining qa legs were run by hand in the wave worktree and pass: cargo test --workspace --all-features --locked -- --ignored, ops msrv --install, cargo clippy --workspace --lib --bins --locked -- -D warnings. ops init --rust --release --check reports one drift (dist-workspace.toml dist.allow-dirty missing) on the landing branch too; it comes from TASK-0326 moving to the ops 0.102 dist-config scaffold while the local ops is 0.98.2.
<!-- SECTION:NOTES:END -->
