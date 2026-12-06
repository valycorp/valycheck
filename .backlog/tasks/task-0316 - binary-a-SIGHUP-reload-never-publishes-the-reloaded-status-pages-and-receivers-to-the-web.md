---
id: TASK-0316
title: 'binary: a SIGHUP reload never publishes the reloaded status pages and receivers to the web'
status: To Do
assignee: []
created_date: '2026-12-06 09:01'
updated_date: '2026-12-06 15:05'
labels:
  - code-review-rust
  - concurrency
dependencies: []
parent_task_id: 'TASK-0319'
modified_files:
  - src/app.rs
  - src/app/alerting.rs
priority: high
ordinal: 1000
dedup_key: 'CONC-1:src/app.rs:Reloader::run'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `src/app.rs:280` (`Reloader::run`), `src/app/alerting.rs:275` (`Alerts::wire_web`)

**What**: the web side can now be replaced after the router is built: `AppState::set_status_pages` (which also drops the status pages' cached entries) and `AppState::set_receivers`, both added by TASK-0288. Nothing in the root crate calls them. `web_state` and `wire_web` set the values once at start and `Reloader::run` reloads the scheduler, the alerting and the maintenance windows on SIGHUP, but not the web. So in the running binary a `[[status_page]]` or a receiver removed from `valycheck.toml` is still served and listed after a reload, an added one is still missing, and a page or receiver that changed is still shown as it was at start.

**Why it matters**: without this call the web fix is inert in the binary. SIGHUP is documented as a live reload, and an operator who removes a public status page believes it is gone.

**Direction**: the `Reloader` needs a clone of the web state (cheap: every field is a shared handle). After a successful reload, call `set_status_pages` with the reloaded pages when they differ from the ones published, and call `set_receivers` where `Alerts::reload` applies new receivers (so a failed receiver rebuild leaves the page as it is). Update the `wire_web` doc, which says the receivers are listed as they were at start.

**Origin**: the root-crate half of TASK-0288 (code-review wave TASK-0307), whose acceptance criterion 5 asks for it to be tracked separately. Goes with TASK-0315, the other half of the same finding.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 After a SIGHUP reload the web serves the reloaded status pages: a removed slug answers the public 404, an added one is served, and a changed one shows its new title and matchers, without a restart.
- [ ] #2 After a SIGHUP reload that applies new receivers, /receivers lists them: no card and no test send for a removed receiver.
- [ ] #3 A test builds the app's parts, runs the reloader over a changed config, and checks the two criteria above through the web state.
<!-- AC:END -->
