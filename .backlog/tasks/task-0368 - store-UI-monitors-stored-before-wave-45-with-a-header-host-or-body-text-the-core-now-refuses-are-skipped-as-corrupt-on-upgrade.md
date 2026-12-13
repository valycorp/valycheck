---
id: TASK-0368
title: 'store: UI monitors stored before wave 45 with a header, host or body text the core now refuses are skipped as corrupt on upgrade'
status: To Do
assignee: []
created_date: '2026-12-12 23:33'
updated_date: '2026-12-13 00:01'
labels:
  - code-review-rust
  - compatibility
dependencies: []
parent_task_id: 'TASK-0375'
modified_files:
  - crates/store/src/monitors.rs
  - crates/core/src/check.rs
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/store/src/monitors.rs:79` (stored check decoding and legacy repair), `crates/core/src/check.rs` (header_rules, url_host, Host, DnsName), `crates/core/src/assertion.rs`

**What**: TASK-0360 (wave 45) tightened what a check accepts at deserialization: header names must be RFC 9110 tokens and values free of control characters, http/ws/mqtt/redis URLs must name a host, Tcp/Ping/Smtp/Snmp hosts and DNS names must not be blank, and body_contains / body_not_contains must not be empty. The web form never refused a header name with a space (pairs() in crates/web/src/manage/form.rs only trimmed it), so a UI monitor stored before this change can hold such a header. Since TASK-0232 a row that no longer decodes is skipped as Error::Corrupt rather than failing every monitor, so after upgrading that monitor silently stops running instead of beating Down.

**Why it matters**: an upgrade drops a user's monitor with only a skipped-row log line; the user gets no alert that the monitor stopped, where before it alerted every interval.

**Origin**: discovered during TASK-0360 while fixing TASK-0328.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 A stored check refused only by the wave-45 load rules is either repaired on load (as repair_legacy_pointers does for JSON pointers) or surfaced to the user (monitor list or startup error), not only skipped with a log line
- [ ] #2 A store test covers a legacy row with a header name holding a space
<!-- AC:END -->
