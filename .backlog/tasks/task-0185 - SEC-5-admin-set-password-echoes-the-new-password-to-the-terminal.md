---
id: TASK-0185
title: 'SEC-5: admin set-password echoes the new password to the terminal'
status: To Do
assignee: []
created_date: '2026-12-02 21:45'
updated_date: '2026-12-02 22:24'
labels:
  - code-review-rust
  - security
dependencies: []
parent_task_id: 'TASK-0192'
modified_files:
  - src/admin.rs
priority: low
ordinal: 1000
dedup_key: 'SEC-5:src/admin.rs:read_password'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `src/admin.rs:18-39` (`read_password`, `read_line`)

**What**: On an interactive terminal, `valycheck admin set-password` prompts `New password (shown as typed):` and reads the line with echo on, so the admin password appears in the terminal, its scrollback and any session recording (tmux logs, `script`, screen sharing). The password then lives in plain `String`s that are never zeroized (`read_line`'s buffer, the returned value, the copy moved into `spawn_blocking`).

**Why it matters**: This is the recovery path for the one account that controls every monitor and receiver. SEC-5 treats secrets as values to keep out of output and to clear after use. Echo being on is documented but still avoidable: turn echo off on a TTY (e.g. `rpassword`), and the piped-stdin path stays as it is.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 On a TTY the password is read with echo disabled; piped stdin keeps working unchanged
- [ ] #2 The prompt no longer says the input is shown
- [ ] #3 Optionally, the password buffer is wrapped in a zeroizing type (secrecy/zeroize) until hashed
<!-- AC:END -->
