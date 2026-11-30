---
id: TASK-0057
title: 'Auth: TOTP second factor for the admin'
status: Done
assignee: []
created_date: '2026-11-30 21:02'
updated_date: '2026-11-30 21:17'
labels:
  - phase-7
  - auth
dependencies: []
parent_task_id: 'TASK-0055'
modified_files: []
priority: medium
ordinal: 1000
dedup_key: 'p7-totp'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Optional TOTP (RFC 6238) second factor for the single admin: enrol from the UI (secret shown as an otpauth:// URI and QR code, confirmed with a code), verify at login after the password, a few one-time recovery codes, and `valycheck admin` able to disable it. Split out of TASK-0055.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Handler tests for TOTP enrol, verify, wrong code, replay and recovery code

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Landed: RFC 6238 TOTP (HMAC-SHA1, 6 digits, 30 s, +/-1 step) with replay protection via admin_totp.last_step (store migration 0008), 10 hashed one-time recovery codes, enrolment on /account with otpauth URI, base32 key and a server-rendered SVG QR code (qrcode crate, no default features), login step /login/code sharing the password rate limiter, UI disable with a code, and valycheck admin disable-totp. Handler tests cover enrol, verify, wrong code, replay, recovery code and rate limiting.
<!-- SECTION:NOTES:END -->
