---
id: TASK-0368
title: 'store: UI monitors stored before wave 45 with a header, host or body text the core now refuses are skipped as corrupt on upgrade'
status: Done
assignee: []
created_date: '2026-12-12 23:33'
updated_date: '2026-12-13 00:08'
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
- [x] #1 A stored check refused only by the wave-45 load rules is either repaired on load (as repair_legacy_pointers does for JSON pointers) or surfaced to the user (monitor list or startup error), not only skipped with a log line
- [x] #2 A store test covers a legacy row with a header name holding a space

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Surfaced rather than repaired: every rule the wave-45 load refuses (header name not a token, control character in a value, URL with no host, blank host or DNS name, empty body text) made the old check beat Down every interval, so no repair keeps the monitor's behaviour. Store::unloadable_monitors lists the Error::Corrupt of each stored monitor that does not decode (row key and rule, never a header value), and the monitor list page (GET /) shows them in an error flash saying they are not running. Store test a_legacy_header_name_with_a_space_is_listed_as_unloadable covers a header name with a space; web test unloadable_monitors_are_named_in_an_error_flash covers the page.
<!-- SECTION:NOTES:END -->
