---
id: TASK-0063
title: 'DUP-1: WebSocket check re-implements the TLS setup and accept-any-certificate verifier of tls.rs'
status: Done
assignee: []
created_date: '2026-12-01 19:49'
updated_date: '2026-12-01 22:29'
labels:
  - code-review-rust
  - duplication
dependencies: []
parent_task_id: 'TASK-0154'
modified_files:
  - crates/checks/src/websocket.rs
  - crates/checks/src/tls.rs
priority: medium
ordinal: 1000
dedup_key: 'DUP-1:crates/checks/src/websocket.rs:AcceptAnyCert'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/checks/src/websocket.rs:53-56`, `crates/checks/src/websocket.rs:116-128`, `crates/checks/src/websocket.rs:207-266` (duplicates `crates/checks/src/tls.rs:23-26`, `crates/checks/src/tls.rs:35-53`, `crates/checks/src/tls.rs:55-111`)

**What**: `websocket.rs` carries its own copy of everything `crate::tls` already provides for the SMTP, Redis and MQTT checks: the two per-policy `LazyLock<Result<Arc<ClientConfig>, String>>` statics (`VERIFYING`/`INSECURE`), the policy match + `ServerName::try_from` + `TlsConnector::connect` sequence with the same error strings, the peer-certificate expiry lookup (`tls::expiry`), and a second `ServerCertVerifier` that accepts any certificate (`AcceptAnyCert`, a ~35-line near-copy of `tls::AnyCertificate`). The only functional difference is `config.alpn_protocols = vec![b"http/1.1".to_vec()]`; the verifying branch is also built differently (`Verifier::new` + `dangerous()` vs `with_platform_verifier()`), so the two copies have already drifted.

**Why it matters**: The duplicated block is the security-sensitive part of the crate (a verifier that deliberately skips certificate validation). Two copies mean a fix or hardening applied to one (signature-scheme handling, protocol versions, verifier construction) silently misses the other, and the "insecure" policy can come to mean different things per check kind.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 websocket.rs builds its TLS connection through crate::tls (for example a connect variant or config constructor taking the ALPN protocols) instead of its own statics and connector code
- [x] #2 Exactly one accept-any-certificate ServerCertVerifier implementation remains in the crate
- [x] #3 The existing wss tests (verify rejects self-signed, insecure accepts and records expiry) still pass via ops test

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.02; parent link cleared at triage so the finding can join a wave.

websocket.rs now connects through crate::tls (tls::connect gained an Alpn argument; Alpn::Http1 configs are separate LazyLock statics) via endpoint::Endpoint::connect. AcceptAnyCert and the websocket statics/tls_config are removed; tls::AnyCertificate is the only accept-any verifier. wss tests pass under the full suite (cargo test --workspace, only the pre-existing TASK-0163 tcp failure on macOS).

<!-- SECTION:NOTES:END -->
