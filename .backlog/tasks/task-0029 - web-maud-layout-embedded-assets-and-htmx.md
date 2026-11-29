---
id: TASK-0029
title: 'web: maud layout, embedded assets and htmx'
status: Done
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-28 22:30'
labels:
  - phase-2
  - web
  - ui
dependencies:
  - TASK-0024
parent_task_id: 'TASK-0003'
modified_files:
  - crates/web/src/views/layout.rs
  - crates/web/assets/
priority: high
ordinal: 1000
dedup_key: 'plan-p2-layout'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Base maud layout (nav, flash messages), one CSS file, vendored htmx.min.js (pinned version, checksum noted), embedded with rust-embed and served with cache headers + ETag. Error pages.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Assets served from the binary with correct content-type and caching
- [x] #2 Layout snapshot test (insta)

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Decisions:
- htmx 2.0.11 (npm latest of 2.x) vendored at crates/web/assets/htmx.min.js; version, source URL and checksums recorded in crates/web/assets/README.md. Verified against unpkg, jsDelivr and the npm tarball (whose sha512 matched the registry integrity).
- One trailing newline appended to htmx.min.js because the end-of-file gate has no exclude; README records the upstream and embedded sha256, and a unit test pins the embedded one.
- Caching: pages link assets as /assets/<file>?v=<first 8 bytes of sha256>. A matching v is served "public, max-age=31536000, immutable"; any other request gets "no-cache" plus a strong ETag (full sha256), and If-None-Match answers 304.
- Content types come from a two-variant enum (css, js); any other file under assets/ (the README) is 404, so no mime_guess feature is needed.
- Layout: views::page(title, Option<&Flash>, &Markup); #flash container is always rendered so htmx can swap into it out of band. Nav links / and /alerts, which later tasks implement.
- Error pages: views::error_page(status, message); router fallback renders the HTML 404.
- New deps: maud 0.27 (axum feature), rust-embed 8.14; insta 1.49 in dev-deps.
<!-- SECTION:NOTES:END -->
