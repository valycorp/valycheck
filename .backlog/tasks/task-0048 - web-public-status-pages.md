---
id: TASK-0048
title: 'web: public status pages'
status: Done
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-29 13:00'
labels:
  - phase-5
  - web
  - public
dependencies:
  - TASK-0029
  - TASK-0030
  - TASK-0021
parent_task_id: 'TASK-0006'
modified_files: []
priority: medium
ordinal: 1000
dedup_key: 'plan-p5-status'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Unauthenticated status pages selecting monitors by label matchers (reuse notify matchers if available, else a small core matcher), uptime bars per monitor, overall state, optional custom title/description. Define in TOML and/or UI. Leak no internal URLs/hosts.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 insta snapshot of rendered page
- [x] #2 Only selected monitors are exposed (test)

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Status pages are [[status_page]] in valycheck.toml (slug, title, description, matchers), parsed in src/config.rs (FileConfig::status_pages; unique slugs, StatusPage::check: non-blank title, no matcher on a reserved label) and served at /status/<slug> without login (/status/ added to the auth guard's public prefixes). crates/web now depends on crates/notify to reuse Matcher (AGENTS.md crate table updated, PLAN decision appended). Defined in TOML only; UI editing not done. Pages are fixed at startup: AppState::with_status_pages(Vec<StatusPage>), so a SIGHUP reload does not change them until the binary rebuilds the state (see note on TASK-0027). Snapshot: crates/web/src/views/snapshots/valycheck_web__views__status__tests__status_page_snapshot.snap; selection/no-leak test: status::tests::only_selected_monitors_are_shown_without_a_login.
<!-- SECTION:NOTES:END -->
