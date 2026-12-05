---
id: TASK-0258
title: 'SEC-11: HttpUrl checks only the shape of a receiver URL, so a URL the HTTP client rejects loads fine and fails at the first alert'
status: To Do
assignee: []
created_date: '2026-12-05 20:08'
updated_date: '2026-12-05 20:30'
labels:
  - code-review-rust
  - sec
dependencies: []
parent_task_id: 'TASK-0303'
modified_files:
  - crates/notify/src/receiver.rs
priority: low
ordinal: 1000
dedup_key: 'SEC-11:crates/notify/src/receiver.rs:HttpUrl'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/notify/src/receiver.rs:161-168` (`HttpUrl` and its doc), `:194-216` (`TryFrom<String> for HttpUrl`), `:180-185` (`scheme_and_host`)

**What**: `HttpUrl::try_from` splits on `://`, takes the text up to the first `/`, `?` or `#` as the authority, strips any `user:pass@`, and rejects anything but `http`/`https`, an empty host and whitespace. The doc says the rest is left to the HTTP client: "the HTTP client parses it fully when it sends". reqwest does, and a URL it cannot parse becomes a `SendError::Transport` ("builder error: ...") on every attempt of every send.

These pass the check and are refused by the client: a port out of range (`https://hooks.example.com:99999/x`), an IPv6 literal without its closing bracket (`http://[::1/hook`), a host with a forbidden character (`http://exa|mple.com/`), nothing but a port after the scheme (`http://user:pass@:8080/`).

**Why it matters**: SEC-11 (format validation at the boundary). The crate's rule is that configuration is validated once, when it loads. A typo in a receiver URL is accepted at start and on reload, the receiver appears in the web UI as configured, and the mistake surfaces only when an alert first reaches that route, as a failed send in the notification history: the moment the receiver was needed. The same check runs for the Alertmanager receiver, where the URL has no query or fragment to explain a refusal.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 HttpUrl::try_from parses the whole URL (url::Url::parse, already a workspace dependency, or an equivalent full parse) and rejects what the HTTP client would reject; the scheme is still limited to http and https and a host is still required
- [ ] #2 Tests reject an out-of-range port, an unterminated IPv6 literal, a host with a forbidden character and an empty host with a port, each with a message that still does not echo the URL's userinfo, path, query or fragment
- [ ] #3 The existing tests pass: http and https URLs with a path, basic auth in the URL, and the secret-hiding error tests
<!-- AC:END -->
