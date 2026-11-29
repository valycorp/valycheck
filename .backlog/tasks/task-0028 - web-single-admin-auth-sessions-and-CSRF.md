---
id: TASK-0028
title: 'web: single-admin auth, sessions and CSRF'
status: Done
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-29 11:05'
labels:
  - phase-2
  - web
  - auth
dependencies:
  - TASK-0024
  - TASK-0020
parent_task_id: 'TASK-0003'
modified_files:
  - crates/web/src/auth.rs
priority: high
ordinal: 1000
dedup_key: 'plan-p2-auth'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
argon2id password; first-run setup decided here (recommended: `valycheck admin set-password` CLI subcommand + a one-time setup page only when no admin exists). tower-sessions on SQLite (same file), secure cookie, login/logout, rate-limit login attempts. CSRF: SameSite=Strict + require `HX-Request` (or Origin check) on mutating requests. Auth middleware guards everything except /push, /healthz, /metrics* (metrics auth: decide, default open on localhost bind), and public status pages.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Handler tests: unauthenticated redirect, login ok/fail, logout
- [x] #2 Mutating request without HX-Request/Origin is rejected

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Done in feat/web-auth. crates/web/src/auth.rs (+ auth/limiter.rs, auth/tests.rs), views/auth.rs; store: migrations/0003_auth.sql, src/admin.rs (Store::admin, create_admin, sessions() -> SqliteStore). AppState is now AppState::new(store, AuthConfig) (no Default); serve uses into_make_service_with_connect_info so the limiter keys on peer IP (without ConnectInfo, all clients share one window). Session store: tower-sessions-sqlx-store 0.16 (sqlx 0.9, same pool); table created by migration 0003, STRICT with expiry_date TEXT (sqlx encodes OffsetDateTime as text); expired sessions are deleted on each login. Login form has username + password; setup requires a 12+ char password. Deviation: no `valycheck admin set-password` CLI yet (binary does not open the store; deferred to TASK-0027). Unknown paths now redirect to /login before auth (404 only after login). Origin check compares with Host only: behind a proxy that rewrites Host, plain form posts are refused (htmx posts still pass via HX-Request); a base_url comparison can be added when the binary passes it.
<!-- SECTION:NOTES:END -->
