---
id: TASK-0187
title: 'API-2: HttpUrl accepts a query or fragment that AlertmanagerReceiver::endpoint then corrupts'
status: To Do
assignee: []
created_date: '2026-12-02 21:45'
updated_date: '2026-12-02 22:24'
labels:
  - code-review-rust
  - api-design
dependencies: []
parent_task_id: 'TASK-0192'
modified_files:
  - crates/notify/src/receiver.rs
  - crates/notify/src/alertmanager.rs
priority: low
ordinal: 1000
dedup_key: 'API-2:crates/notify/src/receiver.rs:HttpUrl'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/notify/src/receiver.rs:195` (`HttpUrl::try_from`), `crates/notify/src/alertmanager.rs:54` (`AlertmanagerReceiver::endpoint`)

**What**: `HttpUrl` only checks the scheme, a non-empty host and no whitespace. `endpoint()` appends `/api/v2/alerts` to the raw string. An Alertmanager `url` with a query or fragment (`http://am:9093/?x=1`, `http://am#a`) is accepted at load and produces `http://am:9093/?x=1/api/v2/alerts`, which posts to the wrong path. The failure shows only at the first send, as a 404 or similar.

**Why it matters**: the validated newtype promises a usable base URL but lets through values its main consumer cannot use. The config error is deferred from load time to the first alert.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 An Alertmanager `url` with a query or fragment is rejected at config load with a pointed error, or `endpoint()` joins the path with a real URL parser
- [ ] #2 A test covers a base URL with a trailing path, a query and a fragment
<!-- AC:END -->
