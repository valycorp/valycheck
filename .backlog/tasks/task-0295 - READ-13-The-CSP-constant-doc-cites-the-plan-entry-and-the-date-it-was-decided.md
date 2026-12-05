---
id: TASK-0295
title: 'READ-13: The CSP constant doc cites the plan entry and the date it was decided'
status: To Do
assignee: []
created_date: '2026-12-05 20:21'
updated_date: '2026-12-05 20:30'
labels:
  - code-review-rust
  - readability
dependencies: []
parent_task_id: 'TASK-0308'
modified_files:
  - crates/web/src/lib.rs
priority: low
ordinal: 1000
dedup_key: 'READ-13:crates/web/src/lib.rs:CONTENT_SECURITY_POLICY'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/web/src/lib.rs:239`

**What**: the doc of `CONTENT_SECURITY_POLICY` ends with "(the public status pages included, by decision (plans/PLAN.md, 2026-12-02))". It tells the reader when the policy was decided and where the decision is journaled, which is the story of the change and not a property of the code. The policy itself, and what it allows and forbids, is already stated in the rest of the sentence.

**Why it matters**: READ-13. A dated reference to a plan entry goes stale the next time the policy is revisited, while it reads as authority. What a reader needs is the end state: one policy for every response, the public status pages included, so no per-route exception exists to keep correct.

**Fix direction**: keep the rule and drop the citation: "Pages load scripts, styles and images from valycheck only (the images include the ones Basecoat's stylesheet carries inline, as `data:`), connect only back to it (the live views' event streams) and are never framed, the public status pages included, so there is no per-route exception to keep correct."
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 The doc of CONTENT_SECURITY_POLICY states the policy and says the public status pages are included, without citing plans/PLAN.md or a date.
- [ ] #2 The decision itself stays recorded in plans/PLAN.md, which is where it belongs.
<!-- AC:END -->
