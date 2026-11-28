---
id: TASK-0009
title: 'Scaffold Cargo workspace and tooling from event0 conventions'
status: Done
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-28 21:11'
labels:
  - phase-0
  - scaffold
dependencies: []
parent_task_id: 'TASK-0001'
modified_files:
  - Cargo.toml
  - clippy.toml
  - rustfmt.toml
  - .ops.toml
  - mise.toml
  - .cargo/config.toml
  - .config/nextest.toml
  - deny.toml
  - .gitignore
priority: high
ordinal: 1000
dedup_key: 'plan-p0-ws'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Create the Cargo workspace (edition 2024, `[workspace.lints]`, `[workspace.dependencies]`) with empty crates `crates/core`, `crates/checks`, `crates/store`, `crates/notify`, `crates/web` and the root `valycheck` binary. Copy and adapt from ~/projects/event0: `clippy.toml`, `rustfmt.toml`, `.ops.toml`, `mise.toml`, `.cargo/config.toml`, `.config/nextest.toml`, `deny.toml` (Apache-2.0 compatible licence allowlist), `.gitignore`, `backlog.config.yml` (project_name valycheck).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Workspace builds with the six members and shared lints
- [x] #2 All config files present and adapted (no event0-specific names)
- [x] #3 `ops verify` and `ops qa` are green

<!-- AC:END -->
