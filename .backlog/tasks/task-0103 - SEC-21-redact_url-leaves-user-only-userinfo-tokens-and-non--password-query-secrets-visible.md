---
id: TASK-0103
title: 'SEC-21: redact_url leaves user-only userinfo tokens and non-`password` query secrets visible'
status: Done
assignee: []
created_date: '2026-12-01 19:50'
updated_date: '2026-12-01 22:25'
labels:
  - code-review-rust
  - security
dependencies: []
parent_task_id: 'TASK-0158'
modified_files:
  - crates/core/src/check.rs
priority: medium
ordinal: 1000
dedup_key: 'SEC-21:crates/core/src/check.rs:redact_url'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/core/src/check.rs:542-591` (`redact_url`, `redact_query_password`), callers at `crates/core/src/check.rs:96-104`, `:142`, `:520-522`

**What**: `redact_url` is the single redaction used by the `Debug` impls of `HttpCheck`/`WebSocketCheck`/`DatabaseCheck`/`RedisCheck`/`MqttCheck`, by the `url_scheme` error text returned to config and web-form users, and by `valycheck-store`'s `PostgresUrl`. It hides only (a) the part of the userinfo after a `:` and (b) a query parameter literally named `password`. Two common credential shapes pass through untouched:

- `crates/core/src/check.rs:552-554`: userinfo with no `:` is returned verbatim (`userinfo.split_once(':')?`), so `wss://TOKEN@host/ws` and `https://sk_live_xxx@api.example.com` are shown in full. The test at `crates/core/src/check.rs:1080` pins this (`mysql://root@db` unchanged). The `WebSocketCheck` doc (`crates/core/src/check.rs:458-460`) nevertheless promises that a token "in its userinfo" is redacted.
- `crates/core/src/check.rs:576-582`: only the key `password` is redacted. For the HTTP and WebSocket checks the usual carriers are `?token=`, `?access_token=`, `?api_key=`/`?apikey=`, `?key=`, `?secret=`, `?auth=`; none is redacted.

Related, same Debug impl: `WebSocketCheck`'s `Debug` prints `send` verbatim (`crates/core/src/check.rs:522`), and the first frame of many WebSocket APIs is the auth message carrying the token.

<!-- scan confidence: candidates to inspect --> Whether a bare user name should be treated as secret is a policy call (for `mysql://root@db` it is not); the doc/behaviour mismatch on `WebSocketCheck` and the query-key list are the concrete defects.

**Why it matters**: SEC-21: no secrets in log output or error messages returned to users. A monitor URL with a token in the query string is the normal way to probe an authenticated health endpoint, and it ends up unredacted in Debug output and in the "URL ... must start with" validation error.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 A documented set of secret-bearing query keys (at least `token`, `access_token`, `api_key`/`apikey`, `key`, `secret`, `auth`, `password`) is redacted, with the same percent-decoding and tab/newline handling `password` gets today
- [x] #2 The treatment of userinfo with no `:` is decided and documented; `WebSocketCheck`'s doc and behaviour agree, and a test covers `wss://TOKEN@host`
- [x] #3 `WebSocketCheck`'s Debug either redacts `send` or its doc states that `send` is printed and must not carry credentials
- [x] #4 Tests cover each newly redacted shape and assert the secret never appears in Debug output or in `Check::check_rules` errors

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.03; parent link cleared at triage so the finding can join a wave.

Fixed in wave TASK-0158 (crates/core/src/check/redact.rs). Secret query keys are the public SECRET_QUERY_KEYS (password, token, access_token, api_key, apikey, key, secret, auth), matched case-insensitively after the same tab/newline stripping and percent-decoding. Decision: a userinfo with no ":" is redacted whole (wss://***@host), since the URL cannot tell a user name from a token; mysql://root@db now shows as mysql://***@db (test updated). WebSocketCheck Debug now shows send as "***"; its doc matches. Tests cover each shape in Debug and in check_rules errors.

<!-- SECTION:NOTES:END -->
