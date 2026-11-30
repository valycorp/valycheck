---
id: TASK-0046
title: 'checks: SMTP server'
status: Done
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-30 18:28'
labels:
  - phase-4
  - checks
dependencies:
  - TASK-0018
  - TASK-0020
parent_task_id: 'TASK-0005'
modified_files: []
priority: low
ordinal: 1000
dedup_key: 'plan-p4-smtp'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Banner/EHLO, optional STARTTLS and cert expiry. Adding a kind touches: core `Check` variant + serde, `checks::run`, form fields in the monitor editor (if p2-crud landed), metrics `kind` label.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Fixture SMTP server test

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Implemented on feat/checks-smtp. crates/checks/src/smtp.rs speaks SMTP itself (greeting, EHLO, STARTTLS, QUIT) over tokio-rustls/ring with rustls-platform-verifier; tests run a fixture SMTP server (plain, STARTTLS and implicit TLS with an rcgen certificate, expiry and min_cert_days, refusals, STARTTLS injection, timeouts) and tests/e2e/kinds.rs runs up/down/flapping/slow/retries against a plain-text fixture. Decision recorded in plans/PLAN.md (2026-11-30).
<!-- SECTION:NOTES:END -->
