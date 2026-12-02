---
id: TASK-0111
title: 'ARCH-1: check.rs is a 990-line module mixing 13 check kinds, URL redaction, Docker and OID parsing'
status: Done
assignee: []
created_date: '2026-12-01 19:50'
updated_date: '2026-12-01 22:25'
labels:
  - code-review-rust
  - architecture
dependencies: []
parent_task_id: 'TASK-0158'
modified_files:
  - crates/core/src/check.rs
  - crates/core/src/lib.rs
priority: medium
ordinal: 1000
dedup_key: 'ARCH-1:crates/core/src/check.rs:module'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/core/src/check.rs` (988 production lines before `#[cfg(test)]` at `:989`; 1399 with tests)

**What**: One file holds the `Check` enum, the config struct, defaults, rules and hand-written `Debug` for all thirteen check kinds, plus three unrelated parsers: URL secret redaction (`redact_url`, `is_scheme`, `redact_query_password`, `percent_decoded`, `:530-612`), Docker naming and addressing (`ContainerName`, `DockerHost`, `valid_tcp_host`, `:692-849`) and SNMP `Oid` parsing (`:902-987`). It exports 25 public items. The rest of the crate is already split one concern per file (`interval.rs`, `assertion.rs`, `step.rs`, `rollup.rs`, `parse.rs`).

**Why it matters**: ARCH-1 flags modules over 500 lines with mixed concerns and more than 10 public items. `redact_url` is security-sensitive code used from another crate (`crates/store/src/database.rs`) and is hard to find and review inside the check definitions; each new check kind grows the same file and its 400-line test module.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 `check.rs` becomes `check.rs` + submodules by concern (e.g. `check/redact.rs`, `check/docker.rs`, `check/snmp.rs`, per-kind files as fits), each under ~500 lines, tests moving with their code
- [x] #2 The public paths re-exported from `lib.rs` are unchanged
- [x] #3 No behaviour change; `cargo test -p valycheck-core` passes

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.03; parent link cleared at triage so the finding can join a wave.

Fixed in wave TASK-0158: check.rs split into check/{database,docker,http,mqtt,push,redact,smtp,snmp,websocket}.rs, largest file 254 lines, tests moved with their code. lib.rs public paths unchanged (only additions). cargo test -p valycheck-core: 91 passed.

<!-- SECTION:NOTES:END -->
