---
id: TASK-0183
title: 'ci: ops release-check lists template-only release waivers as unused'
status: Done
assignee: []
created_date: '2026-12-02 20:23'
updated_date: '2026-12-02 21:33'
labels:
  - ci
dependencies: []
modified_files:
  - .ops.toml
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `.ops.toml` ([foundation.waivers])

**What**: with ops 0.97.0, `ops release-check` (first step of qa) prints "unused waiver" for `.github/workflows/publish-deb.yml` and `cog.toml:from_latest_tag`, although both match drift that `ops init --rust --release --check` reports (template comparison, which release-check does not run). It exits 0, so qa passes, but every qa run prints a misleading "remove it" hint. This is an upstream ops behaviour (rsvalerio/ops); report it there or adapt once ops fixes it.

**Why it matters**: following the hint would make the foundation-release leg of qa fail.

**Origin**: discovered during TASK-0181 while fixing TASK-0179.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 qa output no longer suggests removing waivers that ops init --rust --release --check needs (fixed upstream in ops, or the waivers restructured)

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
2026-12-02: TASK-0182 removed the from_latest_tag waiver, so release-check now flags only the publish-deb.yml waiver as unused. Still upstream ops behaviour.

2026-12-02: reported upstream as rsvalerio/ops TASK-2915. Root cause: check_release (extensions-rust/foundation/src/lib.rs:438) collects drift without the template comparisons but reports every unused waiver on a release path, so waivers that only ops init --rust --release --check uses look unused. Adopt the ops release that fixes TASK-2915, then close this task.

2026-12-02: fixed upstream in ops v0.98.1 (rsvalerio/ops TASK-2915, PR #188). With mise.toml pinned to 0.98.1, ops release-check passes with no unused-waiver hint, ops init --rust --release --check still uses the publish-deb.yml waiver, and ops verify passes.

<!-- SECTION:NOTES:END -->
