---
id: TASK-0266
title: 'CONC-5: DNS check reads the system resolver configuration synchronously on every run'
status: Done
assignee: []
created_date: '2026-12-05 20:11'
updated_date: '2026-12-05 20:45'
labels:
  - code-review-rust
  - concurrency
dependencies: []
parent_task_id: 'TASK-0301'
modified_files:
  - crates/checks/src/dns.rs
priority: low
ordinal: 1000
dedup_key: 'CONC-5:crates/checks/src/dns.rs:resolver'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/checks/src/dns.rs:26-29` (the call), `crates/checks/src/dns.rs:55-79` (`resolver`), `:71` the blocking line

**What**: `dns::run` builds a new resolver for every run. When the check names no resolver, that goes through `TokioResolver::builder_tokio()`, which reads the system configuration synchronously on the calling thread: hickory-resolver 0.26.4 calls `read_system_conf()` in `src/resolver.rs:113`, which ends in `std::fs::read_to_string("/etc/resolv.conf")` (`src/config.rs:831`; the system configuration API on macOS). It runs inside `async fn run`, on a tokio worker thread, and outside `within(timeout, ..)`, so the check's timeout does not cover it either. The builder also starts the resolver's background name-server tasks for each run.

**Why it matters**: It is a small file, so the stall is short, but it is a blocking filesystem call and a syscall-heavy system-configuration read made on an executor thread for every DNS check on every interval. On a runtime shared with all the other checks that is time the worker cannot poll anything else, and on a slow or hung mount (`/etc` on a network filesystem, a container whose resolv.conf is a slow bind mount) it stalls every check scheduled on that worker. The comment on `resolver` explains why there is no cache and no hosts file; it does not cover re-reading the file per run.

**Fix options** (either is fine; the trade-off is stated so the fixer chooses): read the system configuration once per process and keep it in a `LazyLock`, accepting that a changed `resolv.conf` is only picked up at restart, or build the resolver under `tokio::task::spawn_blocking`. The no-cache and no-hosts-file options stay as they are in both cases.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 No synchronous system-configuration read runs on the executor thread in `dns::run` for the system resolver path: the configuration is read once per process, or the resolver is built under `tokio::task::spawn_blocking`
- [x] #2 `the_resolver_never_reads_the_hosts_file` still passes unchanged (no cache, no hosts file), and a test still covers a lookup against a chosen resolver

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Fixed in TASK-0301: the system resolver configuration and options are read once per process into a LazyLock (dns.rs SYSTEM), and system_builder() builds each run's resolver from that copy with the same options builder_tokio() applied. Chosen over spawn_blocking so resolver() stays synchronous and the_resolver_never_reads_the_hosts_file is byte-unchanged. Trade-off accepted as the task describes: a resolv.conf changed while valycheck runs, or unreadable at its first DNS check, is only picked up at restart (a failed read is kept too). ops verify and ops test pass in the wave worktree.
<!-- SECTION:NOTES:END -->
