---
id: TASK-0286
title: 'API-14: PostgresUrl and TotpKey open with a long first paragraph that mixes the summary with its details'
status: Done
assignee: []
created_date: '2026-12-05 20:17'
updated_date: '2026-12-06 08:52'
labels:
  - code-review-rust
  - api-design
dependencies: []
parent_task_id: 'TASK-0306'
modified_files:
  - crates/store/src/database.rs
  - crates/store/src/totp.rs
priority: low
ordinal: 1000
dedup_key: 'API-14:crates/store/src/database.rs:PostgresUrl'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/store/src/database.rs:28` (`PostgresUrl`), `crates/store/src/totp.rs:44` (`TotpKey`)

**What**: rustdoc lifts everything up to the first blank line into the module index, so the first paragraph is the summary. Both of these run on with no blank line:

- `PostgresUrl`: the summary sentence is followed in the same paragraph by the URL form with an example, the `PG*` environment variables, and the redaction of `Debug` and `Display` (about 45 words, past the 200 characters `clippy::too_long_first_doc_paragraph` measures).
- `TotpKey`: one sentence of about 40 words carrying four facts (raw bytes, `[redacted]` in `Debug`, no `Clone`, wiped on drop).

The rest of the crate keeps the summary to one short sentence and moves the detail to following paragraphs, which is what these two need.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 The first paragraph of the PostgresUrl doc is one short summary sentence followed by a blank line; the URL form, the environment variables and the redaction follow as body paragraphs
- [x] #2 The first paragraph of the TotpKey doc is one short summary sentence followed by a blank line; the redaction, the missing Clone and the wipe on drop follow as body paragraphs
- [x] #3 cargo doc builds with clippy::too_long_first_doc_paragraph enabled for these two items without a warning

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
`TotpKey`: one-sentence summary, then redaction, the missing `Clone` and the wipe on drop as body paragraphs. `PostgresUrl`: its summary was already followed by a blank line; what was merged was the next paragraph, now split into the URL form with the `PG*` variables and the redaction. The lint is active workspace-wide (`clippy::pedantic` is `warn`, denied by `-D warnings`): a probe with a 258-character first paragraph on `TotpKey` fails `ops clippy`, and the gate passes on the new docs.
<!-- SECTION:NOTES:END -->
