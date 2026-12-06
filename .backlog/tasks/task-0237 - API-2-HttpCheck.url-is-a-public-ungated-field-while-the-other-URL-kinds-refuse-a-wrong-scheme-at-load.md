---
id: TASK-0237
title: 'API-2: HttpCheck.url is a public ungated field while the other URL kinds refuse a wrong scheme at load'
status: Done
assignee: []
created_date: '2026-12-05 20:07'
updated_date: '2026-12-06 09:55'
labels:
  - code-review-rust
  - api-design
dependencies: []
parent_task_id: 'TASK-0300'
modified_files:
  - crates/core/src/check/http.rs
  - crates/core/src/check.rs
priority: low
ordinal: 1000
dedup_key: 'API-2:crates/core/src/check/http.rs:HttpCheck'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/core/src/check/http.rs:16` (`HttpCheck.url`), `:13-36` (derived `Deserialize`), `crates/core/src/check.rs:280` (test listing `ftp://` as rule-abiding)

**What**: `HttpCheck` derives `Deserialize` with `deny_unknown_fields` and has only public fields, so `http = { url = "ftp://h" }`, `url = "ws://h"` or `url = "u"` all parse. `check.rs:280` pins the first of these as a rule-abiding check. The other URL kinds (`WebSocketCheck`, `MqttCheck`, `RedisCheck`, `DatabaseCheck`) set their URL only through `X::new`, which calls `url_scheme`, and deserialize through `#[serde(try_from = "XDef")]`, so a wrong scheme is refused at load with `URL `...` must start with ...`.

For HTTP the scheme is checked at run time instead: `crates/checks/src/endpoint.rs:98` rejects it on every run. A URL with the wrong scheme loads cleanly and then fails each check, instead of being refused as a config error the way the same mistake is for the five other kinds.

**Why it matters**: `Check`'s doc says each kind's rules "are enforced by the kind's constructor, which deserializing goes through too, so a value that breaks them cannot be built", and `HttpCheck`'s own doc calls it an "HTTP(S) request". The type does not carry that rule; TASK-0195 routed the kinds that had rules through constructors and left HTTP out because it had none. Pasting a `wss://` URL into an HTTP check and an `https://` URL into a WebSocket check currently give two different outcomes.

**Scope and cost**: the check in core is a prefix check, the same one the other kinds do (core has no URL parser, by design). Making `url` private moves `crates/web/src/manage/form.rs:499` and the test helpers in `crates/checks/src/http.rs:382` to the constructor, and the `url = "u"` strings in this crate's tests need a scheme.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 HttpCheck sets its URL through a fallible constructor that accepts http:// and https:// only, and deserializes through it (try_from), like WebSocketCheck
- [x] #2 http = { url = "ftp://h" } and url = "ws://h" are refused at load with a "URL `...` must start with `http://` or `https://`" error; the error shows the URL as redact_url does
- [x] #3 Debug still hides the URL password and header values; the round-trip tests in check.rs and check/http.rs pass with schemed URLs

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
HttpCheck.url is private, set through HttpCheck::new (url_scheme with http/https) and read through url(); deserializing goes through HttpDef via try_from. Callers outside core (crates/checks/src/http.rs, crates/web manage/form.rs and test helpers, crates/store monitors tests) build through new() and set the public fields after, as the WebSocket check's callers do.
<!-- SECTION:NOTES:END -->
