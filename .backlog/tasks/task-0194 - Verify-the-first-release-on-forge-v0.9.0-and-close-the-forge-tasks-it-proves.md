---
id: TASK-0194
title: 'Verify the first release on forge v0.9.0 and close the forge tasks it proves'
status: To Do
assignee: []
created_date: '2026-12-03 11:58'
labels:
  - release
  - forge
dependencies: []
modified_files: []
priority: medium
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
PRs #66 and #67 moved valycheck's release onto forge v0.9.0 (canonical release.yml, publish-deb-dist in service mode reading packaging/deb/package.yml, publish-ghcr, stricter bump) and ops 0.98.2. CI covers the .deb end to end (deb job: deb-from-dist from the spec, then deb-service-smoke), but the release-only paths have never run: custom-publish-deb-dist with spec, custom-publish-ghcr through forge's publish-ghcr (its layer cache starts cold), and bump without owner: or the env RUSTC_WRAPPER= hook. forge TASK-0058, 0061, 0062, 0063 and 0065 are still open on forge's backlog waiting for this proof (0059 and 0064 are already Done there).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 The next feat/fix on main bumps through forge's bump.yml with no owner input and the plain cargo set-version hook, and dispatches Release
- [ ] #2 custom-publish-deb-dist builds amd64 and arm64 .debs from packaging/deb/package.yml and commits both to the rsvalerio/apt pool in one commit
- [ ] #3 apt install valycheck from the pool on a Debian/Ubuntu host gives the enabled-not-started service, /etc/valycheck files root:valycheck 0640 and /var/lib/valycheck valycheck:valycheck 0750
- [ ] #4 custom-publish-ghcr pushes ghcr.io/valycorp/valycheck:<version> and :latest as one amd64+arm64 manifest
- [ ] #5 forge TASK-0058, 0061, 0062, 0063 and 0065 are closed on rsvalerio/forge's backlog (one forge PR), citing the valycheck release run
<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
Wait for the next feat/fix merge. Watch Bump and Release; on failure fix forward in valycheck or file the forge/ops task. Then verify the apt pool commit and the ghcr manifest (docker manifest inspect), install the .deb on a scratch host or container with systemd, and open a forge chore(backlog) PR closing the five tasks.
<!-- SECTION:PLAN:END -->
