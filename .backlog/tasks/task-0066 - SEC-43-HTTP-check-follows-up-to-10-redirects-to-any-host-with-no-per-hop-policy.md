---
id: TASK-0066
title: 'SEC-43: HTTP check follows up to 10 redirects to any host with no per-hop policy'
status: Done
assignee: []
created_date: '2026-12-01 19:49'
updated_date: '2026-12-01 22:39'
labels:
  - code-review-rust
  - security
dependencies: []
parent_task_id: 'TASK-0155'
modified_files:
  - crates/checks/src/http.rs
priority: low
ordinal: 1000
dedup_key: 'SEC-43:crates/checks/src/http.rs:client'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/checks/src/http.rs:58-69` (`redirect::Policy::limited(MAX_REDIRECTS)`), request built at `crates/checks/src/http.rs:94-97`

**What**: The shared reqwest clients follow up to 10 redirects with the stock limited policy. A monitor pointed at an external URL can be answered with `302 Location: http://169.254.169.254/...` or any loopback/private address, and the check follows it from inside the deployment's network (SEC-43 part 4: redirects re-open everything). The check's configured `headers` are attached to the request; to be confirmed: reqwest strips only `Authorization`, `Cookie`, `Proxy-Authorization` and `WWW-Authenticate` on a cross-host hop, so a custom credential header (`X-Api-Key` and similar) set on the monitor would be replayed to whatever host the monitored server redirects to. Assertion failure reasons derived from the fetched body and status are stored and shown, which makes the request more than blind.

**Why it matters**: Probing internal targets the admin names is the product's purpose, so an allowlist on the configured URL is not the ask. The gap is that the *monitored server*, not the admin, chooses the redirect target: a compromised or hostile endpoint can steer the monitor to internal services and can collect non-standard credential headers.

<!-- scan confidence: candidates to inspect -->
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Confirmed (by test) which configured headers are sent on a cross-host redirect hop, and custom headers are not forwarded to a different host unless the monitor opts in
- [x] #2 The redirect behaviour is a deliberate, documented policy: either same-host only by default, a custom Policy applying a check per hop, or a per-monitor setting to disable following
- [x] #3 follows_redirects test is extended to cover a cross-host redirect

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.02; parent link cleared at triage so the finding can join a wave.

Fixed in crates/checks/src/http.rs: the shared clients use redirect_policy(), a Policy::custom that follows at most MAX_REDIRECTS hops, each only to the host the check's URL names (any port) and never from https to http; any other redirect is not followed and its 3xx response is judged (down unless the check asserts a 3xx status). Documented on redirect_policy and in the module doc. Tests: a_redirect_to_another_host_is_not_followed (127.0.0.1 -> localhost: the other host receives no request, so neither X-Api-Key nor Authorization reach it; status 303 is judged), a_redirect_on_the_same_host_keeps_the_headers, a_redirect_loop_is_down, redirects_stay_on_the_host_and_on_https. AC#1: no per-monitor opt-in exists; cross-host hops are never followed, which is stricter than the AC requires (opt-in setting filed as a Triage follow-up).

<!-- SECTION:NOTES:END -->
