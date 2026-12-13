---
id: TASK-0366
title: 'deps: lettre 0.11.24 has five RUSTSEC advisories, so ops deps fails and ops qa stops'
status: To Do
assignee: []
created_date: '2026-12-12 23:29'
updated_date: '2026-12-13 00:01'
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
- [ ] #1 lettre is upgraded to a release with no open advisory (0.11.26 or later) and ops deps passes
- [ ] #2 ops qa runs past ops deps, including the ignored container tests
<!-- AC:END -->
