---
id: TASK-0288
title: 'CONC-1: Status pages and receivers are frozen config snapshots in AppState, so a SIGHUP reload never reaches them'
status: Done
assignee: []
created_date: '2026-12-05 20:18'
updated_date: '2026-12-06 09:01'
labels:
  - code-review-rust
  - concurrency
dependencies: []
parent_task_id: 'TASK-0307'
modified_files:
  - crates/web/src/lib.rs
  - crates/web/src/status.rs
  - crates/web/src/alerts.rs
priority: high
ordinal: 1000
dedup_key: 'CONC-1:crates/web/src/lib.rs:AppState'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/web/src/lib.rs:86` (`status_pages`), `crates/web/src/lib.rs:96` (`receivers`), set once by `with_status_pages` (`lib.rs:188`) and `with_receivers` (`lib.rs:214`) and read from the snapshot at `crates/web/src/status.rs:233` and `crates/web/src/alerts.rs:205`, `alerts.rs:221`

**What**: `AppState` holds the status pages and the receivers as plain `Arc<[..]>` fields, filled once when the binary builds the state (`src/app.rs:web_state`, `src/app/alerting.rs:wire_web`). `serve` hands the state to `router`, which clones it per request; nothing can replace either field afterwards. The binary's SIGHUP reloader (`src/app.rs:Reloader::run`) re-reads the config and updates the scheduler, alerting and maintenance, but there is no setter on the web side for it to call, so after a reload:

- a `[[status_page]]` removed from `valycheck.toml` is still served to anyone at `/status/<slug>`, with the monitors it selected before;
- a page added by the reload answers the public 404;
- a page whose `title`, `description` or `matchers` changed keeps the old ones;
- `/receivers` lists the receivers as they were at start: a removed receiver still has a card and a working "Send test" button, an added one is missing, and a receiver whose target changed is shown with the old target while its test goes to the new one.

The receivers half is made worse in the root crate: `Receivers::replace` (`src/app/alerting.rs:119`) keeps every old sender the new set does not name, so a removed receiver stays in the registry, and `Receivers::notify` still sends to it, for the life of the process. That half belongs to the root crate and is not part of this task; it is named here because the web fix alone leaves test sends to removed receivers possible.

The maintenance page already does this right: it reads the file's windows through `MaintenanceControl::file_windows()` on every request, so a reload reaches it.

**Why it matters**: SIGHUP is documented as a live reload. An operator who removes a public status page or a receiver and reloads believes it is gone; it is not, until the process restarts. The state is exactly the shape CONC-1 describes: a config snapshot, read on nearly every request of those pages and replaced wholesale and rarely, which needs a replaceable cell rather than a value copied into each request.

**Fix direction (inside `crates/web`)**: hold both behind something the binary can replace after the router is built: a `tokio::sync::watch::Receiver<Arc<[StatusPage]>>` / `watch::Receiver<Arc<[ReceiverInfo]>>` taken by the builders, or a small provider trait as `MaintenanceControl` does. The binary then publishes the reloaded values on SIGHUP (one call in `Reloader::run`). When the status pages change, the status entries cache must be dropped with them (`with_status_pages` already resets `status_cache`; the replacement must do the same), so a page whose matchers changed does not serve entries selected by the old ones for up to `ENTRIES_TTL`.

<!-- scan confidence: verified by reading lib.rs, status.rs, alerts.rs and src/app.rs, src/app/alerting.rs; not reproduced at runtime -->
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 After the router is built, the status pages and the receivers shown by the web can be replaced at runtime through an AppState API that the root crate can call; the fields are no longer plain values fixed at construction.
- [x] #2 Replacing the status pages also drops the cached entries of the pages that changed or were removed, so no entry selected by an old matcher is served after the swap.
- [x] #3 A test builds the router, then replaces the status pages and the receivers: a removed slug answers the public 404, an added slug is served with its new title and matchers, and /receivers lists only the new set (no card and no test send for a removed receiver).
- [x] #4 The docs of with_status_pages and with_receivers, and the module docs of status.rs and alerts.rs, say that the values can change after start, instead of implying they are fixed.
- [x] #5 The wiring in the root crate (publishing the reloaded values on SIGHUP) and the Receivers::replace retention are tracked separately, and this task says which half it covers.

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Wave TASK-0307: covers the web half only (crates/web). `AppState` now holds the status pages (with their entries cache) and the receivers behind a replaceable cell (`Latest<T>`, a tokio watch channel holding the latest version); `AppState::set_status_pages` replaces the pages and the cache together, `AppState::set_receivers` replaces the receivers, and both work on every router built from the state or any clone of it. Tests: `replaced_pages_drop_the_cached_entries_of_the_pages_they_replace` (status.rs) and `status_pages_and_receivers_are_replaced_under_a_built_router` (lib.rs).

The two root-crate halves are tracked separately: TASK-0316 (the SIGHUP reloader never calls the setters, so the web fix is inert in the binary until it lands) and TASK-0315 (`Receivers::replace` keeps a removed receiver).
<!-- SECTION:NOTES:END -->
