---
id: TASK-0140
title: 'SEC-21: Push tokens travel in the URL path, which the request trace span records'
status: Done
assignee: []
created_date: '2026-12-01 19:50'
updated_date: '2026-12-01 22:22'
labels:
  - code-review-rust
  - security
dependencies: []
parent_task_id: 'TASK-0161'
modified_files:
  - crates/web/src/lib.rs
  - crates/web/src/push.rs
priority: low
ordinal: 1000
dedup_key: 'SEC-21:crates/web/src/lib.rs:router'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/web/src/lib.rs:233` (`.layer(TraceLayer::new_for_http())`), `crates/web/src/push.rs:62` (`/push/{token}`)

**What**: `TraceLayer::new_for_http()` uses tower-http's default span, which records the full request URI. For `/push/{token}` the URI is the credential (256 random bits that authenticate the heartbeat). At the default `VALYCHECK_LOG=info` the DEBUG-level span is not emitted, but setting the level to `debug` (or `tower_http=debug`) writes every push token to the log. The request metrics already avoid this by labelling with the matched route (`metrics.rs:263-266`).

**Why it matters**: Anyone with read access to debug logs can forge up/down reports for every push monitor.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 The trace layer uses a custom `make_span_with` that records the matched route (or redacts the path under `/push/`) instead of the raw URI
- [x] #2 A test renders the span for a push request and asserts the token is absent

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.06; parent link cleared at triage so the finding can join a wave.

TraceLayer uses make_span_with(request_span), which records method and the MatchedPath route (or <unmatched>), never the URI. Test the_request_span_names_the_route_not_the_push_token captures DEBUG logs and asserts the token is absent and route="/push/{token}" is present.

<!-- SECTION:NOTES:END -->
