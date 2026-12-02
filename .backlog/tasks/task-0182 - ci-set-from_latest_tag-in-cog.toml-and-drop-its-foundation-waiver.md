---
id: TASK-0182
title: 'ci: set from_latest_tag in cog.toml and drop its foundation waiver'
status: Triage
assignee: []
created_date: '2026-12-02 20:23'
labels:
  - ci
dependencies: []
modified_files:
  - cog.toml
  - .ops.toml
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `cog.toml`, `.ops.toml` ([foundation.waivers])

**What**: ops 0.97's release template (`ops init --rust --release --check`) expects `from_latest_tag` in cog.toml; valycheck's cog.toml lacks it, so .ops.toml carries the waiver `"cog.toml:from_latest_tag"`. cog.toml was off-limits in this wave because its pre-bump hook belongs to TASK-0008.05. Also, cog.toml's hook comment still says .cargo/config.toml makes sccache the rustc wrapper, which is no longer true (the wrapper moved to mise.toml [env]); the `env RUSTC_WRAPPER=` hook itself is TASK-0008.05 AC #1.

**Why it matters**: the waiver hides drift from the release template, and cog without from_latest_tag checks the whole history on bump.

**Origin**: discovered during TASK-0181 while fixing TASK-0179.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 cog.toml sets from_latest_tag, its stale .cargo/config.toml comment is corrected, and the cog.toml:from_latest_tag waiver is removed with ops init --rust --release --check still passing
<!-- AC:END -->
