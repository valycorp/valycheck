---
id: TASK-0179
title: 'ci: adopt ops 0.97 release-config check and sccache through mise [env]'
status: Done
assignee: []
created_date: '2026-12-02 20:20'
updated_date: '2026-12-02 20:23'
labels:
  - ci
dependencies: []
parent_task_id: 'TASK-0181'
modified_files:
  - mise.toml
  - .cargo/config.toml
  - .ops.toml
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Adopt the ops half of TASK-0008.05, now that ops v0.97.0 (2026-12-02) ships it: `ops init --rust --release` / `--check` and `ops release-check` in the Rust qa (ops TASK-2903, TASK-2904), and sccache configured through mise [env] instead of .cargo/config.toml (ops TASK-2905).

Steps:
- Bump the ops pin in mise.toml to 0.97.0 and `mise install` it.
- Scaffold or compare the release config with `ops init --rust --release --check`; make `ops foundation` and the new release-check pass in qa. Record any deliberate divergence under [foundation.waivers] in .ops.toml, with its reason.
- Move sccache from `.cargo/config.toml` (`rustc-wrapper`) to mise.toml [env] (RUSTC_WRAPPER), per ops docs, and drop the local RUSTC_WRAPPER overrides and comments that existed only because of the cargo-config wrapper. Leave cog.toml's `env RUSTC_WRAPPER=` hook: it is TASK-0008.05 AC (forge bump), not this task.

Split out of TASK-0008.05 (its AC #6 and #7) on 2026-12-02 at the user's request; the forge items stay there.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 ops init --rust --release --check and the release-config check pass in qa (ops TASK-2903, TASK-2904)
- [x] #2 sccache moved from .cargo/config.toml to mise.toml [env], and the remaining RUSTC_WRAPPER overrides dropped (ops TASK-2905)

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Parent link to TASK-0008 (Phase 7 epic) cleared at triage so the task can join a wave; it still belongs to that epic, alongside TASK-0008.05.

ops pinned to 0.97.0. qa now runs release-check (stack default since 0.97) and a foundation-release leg (ops init --rust --release --check) in place of foundation. Two release drifts waived in .ops.toml with reasons: publish-deb.yml (service .deb; TASK-0008.05 AC #2 replaces it) and cog.toml:from_latest_tag (cog.toml off-limits here; TASK-0182). [lint_actions] allow = ["rsvalerio/forge/"] added per the ops release scaffold. sccache moved to mise.toml [env] RUSTC_WRAPPER; .cargo/config.toml deleted; RUSTC_WRAPPER="" overrides dropped from release.yml and Dockerfile; CI deb job override kept (rust-cache rationale, TASK-0184). cog.toml untouched.

<!-- SECTION:NOTES:END -->
