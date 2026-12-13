---
id: TASK-0357
title: 'SEC-29: is_local looks only at the host, so a remote hostaddr (URL parameter or PGHOSTADDR) beside a local or absent host keeps sslmode=prefer'
status: Done
assignee: []
created_date: '2026-12-12 17:32'
updated_date: '2026-12-12 23:38'
labels:
  - code-review-rust
  - security
dependencies: []
parent_task_id: 'TASK-0363'
modified_files:
  - crates/store/src/database.rs
priority: medium
ordinal: 1000
dedup_key: 'SEC-29:crates/store/src/database.rs:is_local'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/store/src/database.rs:78-88` (`is_local`), used by `with_tls_default` at `:72-74`

**What**: `is_local` calls a server local when `options.get_socket()` is set or `options.get_host()` is a socket path, `localhost` or a loopback address. sqlx-postgres 0.9.1 has a second address field: `hostaddr`, set from the URL's `hostaddr=` parameter (`options/parse.rs`) or from `PGHOSTADDR` (`options/mod.rs:89`), and when it is set the TCP connection goes there, not to `host` (`connection/stream.rs`: `options.hostaddr.map_or_else(|| (&options.host).into(), Into::into)`). So these are judged local and keep sqlx's `prefer` while connecting to another machine:

- `postgres:///valycheck?hostaddr=10.0.0.5` (no host in the URL: sqlx defaults it to `localhost` when no local socket file exists)
- `postgres://u:p@localhost/valycheck?hostaddr=10.0.0.5`
- any URL with a local or absent host while `PGHOSTADDR=10.0.0.5` is in the environment

**Why it matters**: the documented rule is that a server reached over the network gets `verify-full` unless a mode is given. Here the server is reached over the network with unverified TLS that falls back to plaintext, and nothing says so beyond `tls = Prefer` in the connect log line. The secure default is skipped by a connection parameter the locality check does not read.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 The locality decision uses the address sqlx will connect to: with a hostaddr (from the URL or PGHOSTADDR) that is not loopback and no Unix socket in use, the server is not local and gets verify-full unless a mode is given
- [x] #2 A loopback hostaddr, or a Unix socket host (where sqlx ignores hostaddr), is still local
- [x] #3 Tests cover a URL with only a remote hostaddr, a localhost host with a remote hostaddr, and a remote host with a loopback hostaddr

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0327.05; parent link cleared at triage so the wave can own it.

is_local now takes the hostaddr sqlx connects to (URL hostaddr parameter, last wins, else PGHOSTADDR); a Unix socket is local regardless. Test a_remote_hostaddr_is_not_local_whatever_the_host covers hostaddr-only, localhost+remote hostaddr, remote host+loopback hostaddr and PGHOSTADDR.

<!-- SECTION:NOTES:END -->
