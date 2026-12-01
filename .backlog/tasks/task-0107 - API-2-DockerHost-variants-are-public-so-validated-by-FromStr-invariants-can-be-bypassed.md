---
id: TASK-0107
title: 'API-2: DockerHost variants are public, so validated-by-FromStr invariants can be bypassed'
status: Done
assignee: []
created_date: '2026-12-01 19:50'
updated_date: '2026-12-01 22:25'
labels:
  - code-review-rust
  - api-design
dependencies: []
parent_task_id: 'TASK-0158'
modified_files:
  - crates/core/src/check.rs
priority: low
ordinal: 1000
dedup_key: 'API-2:crates/core/src/check.rs:DockerHost'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/core/src/check.rs:771-778` (type), `:791-817` (validation)

**What**: `DockerHost` is `#[serde(try_from = "String")]` and its `FromStr` enforces that a unix path is absolute and that a TCP address is `host:port` with a restricted host charset and a `u16` port. But the variants are plain public tuple variants, `Unix(PathBuf)` and `Tcp(String)`, so `DockerHost::Tcp("anything/at all".into())` or `DockerHost::Unix("relative.sock".into())` constructs a value that never passed those checks (as `crates/core/src/monitor.rs:339` and `crates/checks/src/docker.rs:253,266,348` do in tests). Such a value also does not round-trip: `Display`/`Serialize` writes text that `FromStr` then rejects. Contrast `ContainerName` and `Oid` in the same file, which keep their field private.

**Why it matters**: API-2: a type that encodes an invariant must enforce it; a public field (here, public variant payload) lets anyone bypass the check. `crates/checks/src/docker.rs` uses the `Tcp` address to connect and build the request, trusting the validation.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 A `DockerHost` can only be built through `FromStr`/`TryFrom<String>`/`Default` or constructors that apply the same validation (private payloads or validated newtypes inside the variants)
- [x] #2 Read access (socket path, TCP address) is offered through accessors so `crates/checks/src/docker.rs` still matches on the kind
- [x] #3 Every constructible `DockerHost` round-trips through `to_string().parse()`

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.03; parent link cleared at triage so the finding can join a wave.

Fixed in wave TASK-0158: DockerHost::{Unix(UnixSocket), Tcp(TcpAddress)} with private payloads, accessors path()/as_str(), validated constructor DockerHost::unix(&Path). Test every_docker_host_round_trips.

<!-- SECTION:NOTES:END -->
