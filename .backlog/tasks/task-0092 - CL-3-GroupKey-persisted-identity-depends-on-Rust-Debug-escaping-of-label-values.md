---
id: TASK-0092
title: 'CL-3: GroupKey persisted identity depends on Rust Debug escaping of label values'
status: Done
assignee: []
created_date: '2026-12-01 19:49'
updated_date: '2026-12-01 22:39'
labels:
  - code-review-rust
  - cl
dependencies: []
parent_task_id: 'TASK-0157'
modified_files:
  - crates/notify/src/group.rs
priority: low
ordinal: 1000
dedup_key: 'CL-3:crates/notify/src/group.rs:GroupKey::of'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/notify/src/group.rs:40-53`

**What**: `GroupKey::of` builds the key with `write!(key, "{comma}{name}={value:?}")`. The key is persisted in the notification log and compared after a restart to decide whether a group was already notified (`Dispatcher::restore`, `needs_update`); its doc says "Stable across restarts while the routes are". `Debug` for `str` is not a stable format: which characters it escapes (non-printable and grapheme-extending code points) follows the Unicode tables shipped with the toolchain and has changed between Rust releases. `Fingerprint`'s doc in `alert.rs` rejects `DefaultHasher` for exactly this reason.

**Why it matters**: CL-3 (an undocumented assumption a persisted format rests on). After a toolchain upgrade, a group whose label values contain affected characters gets a different key, its stored last send no longer matches, and every such open group is notified again on the first start of the new build. Dormant for ASCII label values.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Group keys are built with an escaping function the crate owns (escape `\` and `"` explicitly), with output identical to today's for printable ASCII values
- [x] #2 A test pins the key for values containing a quote, a backslash and a non-ASCII character

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Filed by review tracking task TASK-0062.04; parent link cleared at triage so the finding can join a wave.

Wave TASK-0157: GroupKey::of quotes values with route::write_quoted (identical to {:?} for printable ASCII). Test pins keys for quote, backslash, e-acute, combining accent and tab.

<!-- SECTION:NOTES:END -->
