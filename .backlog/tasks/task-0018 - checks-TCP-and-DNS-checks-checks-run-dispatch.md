---
id: TASK-0018
title: 'checks: TCP and DNS checks; checks::run dispatch'
status: Done
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-28 22:31'
labels:
  - phase-1
  - checks
dependencies:
  - TASK-0013
parent_task_id: 'TASK-0002'
modified_files:
  - crates/checks/src/lib.rs
  - crates/checks/src/tcp.rs
  - crates/checks/src/dns.rs
priority: high
ordinal: 1000
dedup_key: 'plan-p1-tcpdns'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Establish `pub async fn run(&Check) -> Outcome` dispatch in `crates/checks` (Push returns nothing: it is passive). TCP connect with timeout. DNS via hickory-resolver: name, record type, optional resolver, expected values.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 TCP: open/closed/timeout fixture tests
- [x] #2 DNS: tests against a local hickory test server or fixture (no internet in tests)

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
checks::run dispatches on the check kind; Http returns a down "not implemented yet" outcome until TASK-0017, Push a down "passive" outcome (the scheduler must not run push checks; TASK-0025). Decision: TcpCheck/DnsCheck carry no timeout field in core, so run() uses checks::DEFAULT_TIMEOUT (10s) for them; the per-kind runners take the timeout as a parameter so a later core field can feed it. DNS: resolver built per run with cache_size 0 and attempts 1, UDP then TCP to the given ip:port or the system resolver; answers are filtered to the asked record type and expected values compare ignoring ASCII case and a trailing dot. Tests use a local UDP responder built on hickory-proto (re-exported by hickory-resolver, no extra dev-dependency); the TCP timeout fixture fills a listener's accept queue so further SYNs are dropped.
<!-- SECTION:NOTES:END -->
