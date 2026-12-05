---
id: TASK-0271
title: 'READ-11: SNMP OID encoding leaves the BER first-two-arc offsets (40, 80, 2 * u32::MAX) unexplained'
status: Done
assignee: []
created_date: '2026-12-05 20:11'
updated_date: '2026-12-05 20:45'
labels:
  - code-review-rust
  - readability
dependencies: []
parent_task_id: 'TASK-0301'
modified_files:
  - crates/checks/src/snmp.rs
priority: low
ordinal: 1000
dedup_key: 'READ-11:crates/checks/src/snmp.rs:decode_oid'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/checks/src/snmp.rs:281-285` (`encode_oid`), `:307-334` (`decode_oid`; the bounds at `:314` and the split at `:323-328`)

**What**: BER packs the first two arcs of an OID into one subidentifier: `40 * arc0 + arc1` for arcs 0 and 1, and `80 + arc1` for arc 2. The code hard-codes those offsets as bare literals: `saturating_mul(40)` (`:283`), the ranges `0..40`, `40..80` and the subtractions `- 40` and `- 80` (`:325-327`), and the bound `u32::MAX * 2` on a decoded subidentifier (`:314`). The only explanation is half a sentence in the `encode_oid` doc ("The first two arcs as one subidentifier"). Nothing says why 40 and 80, or why a subidentifier may be twice an arc's maximum.

**Why it matters**: These are wire-format constants: changing one of them silently produces OIDs no agent understands, and the `* 2` bound exists only so that the first subidentifier of `2.x` can be decoded before the `u32::try_from` check rejects what does not fit. A reader who knows SNMP recognizes them; a reader who does not cannot tell a protocol rule from an arbitrary choice. One doc paragraph on the pair of functions (the X.680 rule, and why the bound is `2 * u32::MAX`) covers all of it; the numbers themselves can stay inline or become named constants.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 `encode_oid` and `decode_oid` document the rule the literals 40 and 80 encode (the first two arcs share one subidentifier: `40 * a + b` under 0 and 1, `80 + b` under 2) and why a decoded first subidentifier is allowed up to `2 * u32::MAX`
- [x] #2 `oids_round_trip_through_ber` and `any_oid_round_trips` pass unchanged
- [x] #3 The existing expiry tests (`rediss_follows_the_tls_policy_and_records_the_expiry`, `mqtts_keeps_the_certificate_expiry_when_the_broker_refuses`, `wss_reports_the_certificate_and_follows_the_tls_policy`) pass with unchanged expectations

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Fixed in TASK-0301: the doc comments of encode_oid and decode_oid state the X.690 8.19.4 rule (40 * a + b under root arcs 0 and 1, 80 + b under 2, which the same multiplication gives) and why a decoded subidentifier may reach 2 * u32::MAX. The numbers stay inline, as the task allows, next to the text that explains them. No code change; oids_round_trip_through_ber, any_oid_round_trips and the expiry tests are untouched and pass.
<!-- SECTION:NOTES:END -->
