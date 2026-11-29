---
id: TASK-0034
title: 'Headless browser-level smoke test for the dashboard'
status: Done
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-29 15:04'
labels:
  - phase-2
  - integration
dependencies:
  - TASK-0031
  - TASK-0032
  - TASK-0033
  - TASK-0027
parent_task_id: 'TASK-0003'
modified_files:
  - tests/smoke.rs
priority: medium
ordinal: 1000
dedup_key: 'plan-p2-smoke'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Start the real binary on an ephemeral port with a temp data dir; drive with a headless client (reqwest + cookie store + scraper is enough; no browser needed unless htmx behaviour must be checked). Flow: set password, login, create monitor against a fixture server, see it go Up, pause, delete.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Smoke test runs in `ops qa`

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Implemented as tests/e2e/dashboard.rs, a module of the existing e2e test binary (tests/e2e/main.rs), not a separate tests/smoke.rs, so it reuses the e2e harness (Sandbox, Valycheck::start on an ephemeral port with a temp data dir, eventually() polling with a deadline, the HTTP fixture server, raw HTTP request()).
Deviation: no reqwest/cookie store/scraper dev-dependencies. A small Browser struct over the harness's request() carries the one session cookie and sends Origin on form posts / HX-Request on htmx posts; the HTML is checked with string matching (form field names, pill text in the list row and the detail #status block). Zero new dependencies, per the minimal-deps rule.
Flow: first-run setup (redirects / -> /login -> /setup), logout, wrong then right login, create an HTTP monitor through POST /monitors/new (fields checked against the rendered form) against the fixture's /up, wait for Up on list and detail, a forged POST without Origin/HX-Request gets 403, pause (Paused on both pages, Resume button shown), resume (Up again, new beats), delete via htmx (HX-Redirect: /), then 404 and no monitor or beats in the store. Runs in about 3s; no sleeps besides the harness's 50ms poll.
<!-- SECTION:NOTES:END -->
