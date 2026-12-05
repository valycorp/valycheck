---
id: TASK-0268
title: 'API-18: Endpoint::connect returns Box<dyn Stream> where a concrete two-variant enum fits'
status: To Do
assignee: []
created_date: '2026-12-05 20:11'
updated_date: '2026-12-05 20:30'
labels:
  - code-review-rust
  - api-design
dependencies: []
parent_task_id: 'TASK-0301'
modified_files:
  - crates/checks/src/endpoint.rs
priority: low
ordinal: 1000
dedup_key: 'API-18:crates/checks/src/endpoint.rs:Endpoint::connect'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/checks/src/endpoint.rs:90-92` (`Stream`), `:122-137` (`Endpoint::connect`), the boxing at `:131` and `:136`

**What**: `Endpoint::connect` returns `Box<dyn Stream>`, and `Stream` (`endpoint.rs:90-92`) is an empty blanket trait that exists only so a `TcpStream` and a `TlsStream<TcpStream>` can be boxed to the same type. Every consumer is already generic over the stream (`redis::commands<S>`, `mqtt::conversation<S>`, `websocket::exchange<S>`), so nothing needs type erasure here.

**Why it matters**: The API ladder is concrete type, then generic, then `dyn`, and this stops one rung early: a private two-variant enum (`Plain(TcpStream)` / `Tls(TlsStream<TcpStream>)`) implementing `AsyncRead` and `AsyncWrite` says what the connection is, removes the trait, the allocation and the vtable per check run, and lets `expiry` be a method on the same type. The cost today is negligible (one allocation per run on a cold path), so this is a design-consistency item, not a performance one.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 `Endpoint::connect` returns a concrete type (an enum over the plain TCP stream and the TLS stream) rather than `Box<dyn Stream>`, and the `Stream` trait is removed or no longer used as a `dyn` target
- [ ] #2 The TLS expiry is still reported for the secure scheme, and the existing redis, mqtt and websocket TLS tests pass unchanged
<!-- AC:END -->
