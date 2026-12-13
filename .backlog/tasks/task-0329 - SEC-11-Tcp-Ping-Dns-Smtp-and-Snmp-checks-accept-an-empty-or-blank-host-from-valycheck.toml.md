---
id: TASK-0329
title: 'SEC-11: Tcp, Ping, Dns, Smtp and Snmp checks accept an empty or blank host from valycheck.toml'
status: Done
assignee: []
created_date: '2026-12-12 17:26'
updated_date: '2026-12-12 23:33'
labels:
  - code-review-rust
  - security
dependencies: []
parent_task_id: 'TASK-0360'
modified_files:
  - crates/core/src/check.rs
  - crates/core/src/check/smtp.rs
  - crates/core/src/check/snmp.rs
priority: low
ordinal: 1000
dedup_key: 'SEC-11:crates/core/src/check.rs:TcpCheck'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/core/src/check.rs:141` (`TcpCheck.host`), `crates/core/src/check.rs:151` (`DnsCheck.name`), `crates/core/src/check.rs:195` (`PingCheck.host`), `crates/core/src/check/smtp.rs:21` (`SmtpCheck.host`), `crates/core/src/check/snmp.rs:20` (`SnmpCheck.host`); related: `crates/core/src/check.rs:115` (`url_scheme` accepts `http://` with nothing after it)

**What**: These fields are plain public `String`s with a derived `Deserialize`, so `check = { tcp = { host = "", port = 1 } }`, `ping = { host = "  " }` or `dns = { name = "" }` load without complaint. The only non-blank rule lives in the web crate, which re-checks each one by hand: `required("Host", ...)` at `crates/web/src/manage/form.rs:464`, `:469`, `:515`, `:609` and `required("Name to look up", ...)` at `:635`. The config-file path and the store's rows get no such check. The URL kinds have the same gap one level down: `url_scheme` only looks at the scheme, and the missing host surfaces at run time as `UrlError::NoHost` (`crates/checks/src/endpoint.rs:154`).

**Why it matters**: The rule is enforced by one caller instead of by the type, which is the duplication `Check`'s docs say the constructors remove ("a value that breaks them cannot be built"). A blank host in the file is accepted at startup and then shows as a service that is down.

<!-- scan confidence: candidates to inspect -->
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 A blank host or DNS name is refused when a Tcp, Ping, Dns, Smtp or Snmp check is built or deserialized, with an error naming the field
- [x] #2 The web form relies on the core rule instead of its own required() calls for these fields, or the two are shown by a test to agree
- [x] #3 Decide and record whether a URL with an empty authority (http://, redis://) is refused at load too

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0327.03; parent link cleared at triage so the wave can own it.

New core newtypes Host and DnsName (non-blank, serde via FromStr) back TcpCheck.host, PingCheck.host, SmtpCheck.host, SnmpCheck.host and DnsCheck.name, so a blank value cannot be built or deserialized; the error is "invalid host ``: it must not be blank" / "invalid DNS name ...". AC#2: the web form now parses every one of these fields through the core type (parsed::<Host>/DnsName after required()), so the core rule is what admits the value; required() stays only for its friendlier "Host is required." message. AC#3 decision: a URL with no host is refused at load for http(s), ws(s), mqtt(s) and redis(s) (url_host in check.rs, "URL `...` has no host"); postgres and mysql URLs keep an empty authority allowed, since postgres:///db?host=/run/postgresql names a Unix socket.

<!-- SECTION:NOTES:END -->
