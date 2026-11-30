---
id: TASK-0057
title: 'Auth: TOTP second factor for the admin'
status: To Do
assignee: []
created_date: '2026-11-30 21:02'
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
- [ ] #1 Handler tests for TOTP enrol, verify, wrong code, replay and recovery code
<!-- AC:END -->
