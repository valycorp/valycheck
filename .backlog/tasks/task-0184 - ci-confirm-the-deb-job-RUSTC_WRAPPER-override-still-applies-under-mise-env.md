---
id: TASK-0184
title: 'ci: confirm the deb job RUSTC_WRAPPER override still applies under mise [env]'
status: Done
assignee: []
created_date: '2026-12-02 20:23'
updated_date: '2026-12-02 22:12'
labels:
  - ci
dependencies: []
modified_files:
  - .github/workflows/ci.yml
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `.github/workflows/ci.yml` (deb job env)

**What**: sccache now comes from mise.toml [env] (RUSTC_WRAPPER = "sccache"). The CI deb job sets job-level `RUSTC_WRAPPER: ""` to build without sccache (target/ is cached with rust-cache instead). If jdx/mise-action exports mise's [env] to GITHUB_ENV, that may override the job-level value, so the override could be dead. Builds still work either way (mise-action installs the sccache pin), so this is only about whether the override does anything.

**Why it matters**: a dead override with a comment claiming otherwise misleads; sccache on a cold runner adds overhead for nothing.

**Origin**: discovered during TASK-0181 while fixing TASK-0179.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 a CI run shows which RUSTC_WRAPPER the deb build uses, and the override is either kept with an accurate comment or dropped (or the mise-action env export disabled)

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
2026-12-02: CI run 46963140674 showed the override was dead: mise-action exported RUSTC_WRAPPER=sccache to GITHUB_ENV, and every deb step from the build on ran with it. Fixed by mise-action env: false in the deb job (tools stay on PATH via export_path) and the job-level override removed.

Correction (2026-12-02, PR #60): env: false alone was not enough. mise-action also puts its shims on PATH, and a mise shim applies mise.toml's [env] on every call, so cargo still ran rustc through sccache (the step env merely no longer showed it). The deb job now also sets add_shims_to_path: false and install_args: rust; CI then built the .deb with sccache not even installed.

<!-- SECTION:NOTES:END -->
