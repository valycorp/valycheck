---
id: TASK-0289
title: 'DUP-1: Two format_percent helpers drifted apart, and the charts copy rounds 99.999% uptime to 100.00%'
status: Done
assignee: []
created_date: '2026-12-05 20:19'
updated_date: '2026-12-06 09:47'
labels:
  - code-review-rust
  - duplication
dependencies: []
parent_task_id: 'TASK-0308'
modified_files:
  - crates/web/src/views/charts.rs
  - crates/web/src/views/monitors.rs
priority: medium
ordinal: 1000
dedup_key: 'DUP-1:crates/web/src/views/charts.rs:format_percent'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/web/src/views/charts.rs:258` (`format_percent`) beside `crates/web/src/views/monitors.rs:350` (`format_percent`); used at `charts.rs:104` (`uptime_label`), `charts.rs:133`, `charts.rs:144` (`bar_tooltip`)

**What**: the crate has two private functions with the same name and signature that format an uptime percentage, and they disagree:

- `views::monitors::format_percent` floors to two decimals. Its doc states the rule: "Two decimals, rounded down, so 99.999% never reads as 100%", and its test pins `format_percent(99.999) == "99.99%"`.
- `views::charts::format_percent` rounds with `{percent:.2}` and only shortens an exact `>= 100.0`. So `format_percent(99.999)` is `"100.00%"` (one failed check in a hundred thousand).

The second one is a copy that drifted. It feeds the uptime bar strip's `aria-label` and `<title>` ("Uptime 100.00%") and every bar's tooltip (for 99999 up and 1 down: "100.00% up (99999 of 100000 checks)"). That strip is rendered by the monitor list, the detail page, the public status pages and the uptime badges, so the same rollup can read `99.99%` in the "Uptime 24h" cell (the monitors helper) next to a bar strip whose tooltip and accessible name say `100.00%`, on a strip whose bar is coloured degraded. Screen-reader users get the rounded figure only.

**Why it matters**: a monitoring tool must never report full uptime for a period in which something failed. The crate already states that invariant in the monitors helper; the duplicate silently breaks it wherever the charts speak.

**Fix direction**: one helper, with the floor, in one place (`views::monitors` already exports it to the status page and the badge; move it to a shared module if `charts` must not depend on `monitors`), and delete the charts copy. Add the boundary case to its test: 99.999 reads `99.99%`, and so does every value below 100.

<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Only one function formats an uptime percentage, and the uptime bar strip's aria-label, its title and each bar's tooltip go through it.
- [x] #2 A rollup with any failed check never renders as 100% anywhere: a test renders a strip over a rollup of 99999 up and 1 down and asserts that neither the label nor a tooltip contains the text 100.
- [x] #3 The helper's test covers the rounding boundary (99.999 gives 99.99%, 100 gives 100%, 0 gives 0%).

<!-- AC:END -->
