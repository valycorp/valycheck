---
id: TASK-0184
title: 'ci: confirm the deb job RUSTC_WRAPPER override still applies under mise [env]'
status: Triage
assignee: []
created_date: '2026-12-02 20:23'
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
- [ ] #1 a CI run shows which RUSTC_WRAPPER the deb build uses, and the override is either kept with an accurate comment or dropped (or the mise-action env export disabled)
<!-- AC:END -->
