---
id: TASK-0263
title: 'TEST-20: closed_port treats a released ephemeral port as closed, so another process can take it and turn the refused-connection tests into a hang'
status: Done
assignee: []
created_date: '2026-12-05 20:09'
updated_date: '2026-12-06 08:54'
labels:
  - code-review-rust
  - test
dependencies: []
parent_task_id: 'TASK-0304'
modified_files:
  - crates/notify/src/email/tests.rs
priority: low
ordinal: 1000
dedup_key: 'TEST-20:crates/notify/src/email/tests.rs:closed_port'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/notify/src/email/tests.rs:155-159` (`closed_port`), used at `:294` and `:307`

**What**: `closed_port` binds a listener on `127.0.0.1:0`, reads the port number, drops the listener and returns the number as "a port on localhost nothing listens on". Between the drop and the client's connection, any other process on the host can bind that port: another test binary's fixture (test binaries run in parallel), or anything else. The two tests then reach a live server instead of a refused connection: `a_refused_connection_fails_the_send` waits for an SMTP greeting that never comes, and fails on the 30s SMTP deadline with a timeout error instead of `Transport`; `a_connection_error_is_recorded_in_the_send_history` records a timeout.

**Why it matters**: TEST-20 (ports that collide between tests). The rule's own fix, binding to port 0, is what makes the number free again a line later. The window is short and the failure would be rare and would look like a flaky timeout rather than a port problem, which is the expensive kind.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 The refused-connection tests get their error from a port that is held for the whole test and cannot be reused by another process, or from a Mailer pointed at a port that is guaranteed unreachable without a release-then-connect step
- [x] #2 Both tests still assert SendError::Transport with the server in the message, and neither depends on the SMTP timeout

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Fixed in TASK-0304: refused_port binds a listener without address reuse, takes one connection on it and drops the listener; the connected pair holds the port for the whole test and nothing listens on it, so connections are refused at once and no ephemeral allocation lands on the port. A socket bound but not listening was tried first and does not work: macOS lets that connection time out instead of refusing it.
<!-- SECTION:NOTES:END -->
