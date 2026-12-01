---
id: TASK-0095
title: 'READ-7: admin_command treats every AdminCommand other than SetPassword as DisableTotp'
status: To Do
assignee: []
created_date: '2026-12-01 19:49'
updated_date: '2026-12-01 22:06'
labels:
  - code-review-rust
  - readability
dependencies: []
parent_task_id: 'TASK-0153'
modified_files:
  - src/main.rs
priority: medium
ordinal: 1000
dedup_key: 'READ-7:src/main.rs:admin_command'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `src/main.rs:76-88`

**What**: `let AdminCommand::SetPassword { username } = action else { return match disable_totp(settings) { .. } };` uses the `else` branch of a let-else as the handler for `AdminCommand::DisableTotp`. The `else` is a wildcard over an enum the crate owns: a third `AdminCommand` variant compiles without change and runs `disable_totp`.

**Why it matters**: The silent default is "turn the admin's second factor off and delete its recovery codes". An exhaustive `match` makes a new subcommand a compile error here instead.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 admin_command matches AdminCommand exhaustively with no wildcard or let-else fallthrough
- [ ] #2 Each variant is handled by its own named function
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.01; parent link cleared at triage so the finding can join a wave.
<!-- SECTION:NOTES:END -->
