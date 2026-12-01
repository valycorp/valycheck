---
id: TASK-0143
title: 'SEC-29: HTML pages are served without Content-Security-Policy, frame or referrer headers'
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
priority: low
ordinal: 1000
dedup_key: 'SEC-29:crates/web/src/lib.rs:router'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/web/src/lib.rs:211-236` (`router`); the only response that sets a policy is the SVG badge (`crates/web/src/badge.rs:80-85`)

**What**: No layer or view adds `Content-Security-Policy`, `X-Frame-Options`/`frame-ancestors`, `X-Content-Type-Options` or `Referrer-Policy` to the HTML responses. The pages load only same-origin scripts and styles from `/assets/`, so a strict policy (`default-src 'self'`, `frame-ancestors 'none'`) would fit as they are.

**Why it matters**: Escaping in maud is the single defence against script injection in pages that render monitor names, labels, check messages and webhook errors; a policy makes a future escaping slip non-exploitable. The edit page shows push URLs containing tokens, which `Referrer-Policy: same-origin` (or `no-referrer`) keeps out of outbound requests.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Every HTML response carries a CSP that allows only same-origin scripts, styles and connections and forbids framing, plus `X-Content-Type-Options: nosniff` and a `Referrer-Policy`
- [x] #2 The htmx SSE pages and inline SVG charts still work under the policy (a test asserts the headers on a page and on an error page)

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.06; parent link cleared at triage so the finding can join a wave.

A map_response layer adds Content-Security-Policy "default-src 'self'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'", X-Content-Type-Options: nosniff and Referrer-Policy: same-origin to every response that does not set its own (the badge keeps its stricter policy). The layout sets htmx-config includeIndicatorStyles=false so htmx does not inject an inline <style> the policy would block (no page uses indicators). Test pages_and_error_pages_carry_the_security_headers covers /setup and the CSRF 403 error page.

<!-- SECTION:NOTES:END -->
