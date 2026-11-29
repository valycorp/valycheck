---
id: TASK-0017
title: 'checks: HTTP check with assertions and TLS expiry'
status: Done
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-29 11:01'
labels:
  - phase-1
  - checks
dependencies:
  - TASK-0013
  - TASK-0015
parent_task_id: 'TASK-0002'
modified_files:
  - crates/checks/src/http.rs
priority: high
ordinal: 1000
dedup_key: 'plan-p1-http'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
`checks::run` for `Check::Http` with reqwest (rustls): method, url, headers, timeout, TLS policy (verify / ignore), redirects. Capture peer certificate not_after for `CertExpiresAfter` and for `valycheck_monitor_cert_expiry_timestamp_seconds`. Body read capped (size limit). Maps to `Outcome` via core assertions.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Fixture-server tests (axum on 127.0.0.1:0): up, down (5xx), slow (timeout), body/json assertions
- [x] #2 TLS test with a self-signed rcgen cert: expiry captured, verify policy honoured

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
From TASK-0015 (PR #8) and TASK-0018 (PR #9): fill core HttpResponse { status, body, elapsed, cert_expires_at } and call Assertion first_failure(&assertions, &response, now). checks::run currently returns a Down "not implemented yet" outcome for Http; replace it.

Implemented in crates/checks/src/http.rs (PR feat/checks-http).
- reqwest 0.13 with default-features off and only rustls-no-provider (no native-tls, no http2, no proxy/charset). Crypto provider: ring, installed as the rustls process default on first client build if none is installed (ring is what rcgen and the rest of the tree already use; avoids aws-lc-rs and its C build). Certificate verification is rustls-platform-verifier (system roots), which reqwest pulls in.
- Cert parsing: x509-cert (RustCrypto, default features off: der + spki + const-oid only), chosen over x509-parser (nom, asn1-rs, der-parser, oid-registry, time, ...): smaller tree, shares the der stack maintained by RustCrypto, and only TBS validity.not_after is needed. An unparseable leaf yields cert_expires_at None.
- Two shared clients (one per TlsPolicy) built lazily; pool_max_idle_per_host(0) so every run opens a fresh connection and sees the handshake and the certificate. Timeout is per request and covers the whole exchange including the body. Redirects: limited(10). Body read capped at 1 MiB; the rest is left unread and assertions see the first 1 MiB (truncated, not a failure).
- Deviation: a check with no assertions asserts status 2xx (recorded in PLAN.md Decisions). Any explicit assertion list replaces that default entirely.
- Beat reasons: "GET request timed out after 300ms", "GET request failed: <reqwest error chain>" (URL stripped, since it may carry secrets), "invalid header name ...", plus core's assertion reasons. A response that fails an assertion still reports latency and cert_expires_at.
- Tests: axum fixture on 127.0.0.1:0 (up, 503, explicit 5xx accepted, timeout via a never-answering handler, refused, body/json assertions, method + headers, redirect, body cap, invalid header) and an HTTPS fixture (tokio-rustls listener for axum::serve, rcgen self-signed cert expiring 2031-01-02): Insecure captures the exact expiry and evaluates cert_expires_after; Verify rejects the self-signed cert.

<!-- SECTION:NOTES:END -->
