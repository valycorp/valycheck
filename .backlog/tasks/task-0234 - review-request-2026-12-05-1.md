---
id: TASK-0234
title: 'review-request-2026-12-05-1'
status: Done
assignee: []
created_date: '2026-12-05 19:32'
updated_date: '2026-12-05 20:22'
labels:
  - code-review-request
  - code-review
  - qa
dependencies: []
modified_files: []
priority: low
ordinal: 1000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Execute this review request by running one subagent per open subtask. Each subtask is one review target; its review is the `code-review-rust` skill in formal mode, which files every finding as a Triage task and never as a prose report.

1. List the subtasks still to run: `ops backlog task list --parent TASK-0234 --status "To Do" --plain`.
2. Mark this task started: `ops backlog task edit TASK-0234 -s "In Progress" --plain`.
3. Spawn one subagent per listed subtask, **at most 4 at a time**; start the next one as soon as one returns. Give each the prompt: "Run a formal review with the `code-review-rust` skill against `<path>` (`<name>`). Tracking task: `<subtask-id>`." — the subtask's description has its name, path and id. The skill links its findings to the tracking task and marks the subtask Done.
4. Wait for every subagent to return. Never end the turn with one still running.
5. Check the result: `ops backlog task list --parent TASK-0234 --plain`. Rerun a subtask that is not Done once; if it fails again, leave it open and record why.
6. Close this task with `ops backlog task edit TASK-0234 -s Done --append-notes "<subtasks run, findings filed per subtask>" --plain` — only when every subtask is Done. Otherwise append the same note and leave it In Progress.
7. Print `ops backlog task list --status Triage --plain` and stop. Grouping the findings into waves (`code-review-triage`) is a separate step.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Ran 6 subtasks (TASK-0234.01 to .06), one subagent each, formal code-review-rust, read-only, no gates run. All Done. Findings filed to Triage, 61 total: .01 valycheck (root) 13 (TASK-0236 high, 0239, 0240, 0241, 0242, 0245, 0246, 0247, 0248, 0251, 0252, 0253, 0254); .02 valycheck-checks 15, all low (TASK-0264 to 0278); .03 valycheck-core 6 (TASK-0235, 0237, 0244, 0250, 0256, 0259); .04 valycheck-notify 10 (TASK-0238, 0243, 0249, 0255, 0257, 0258, 0260, 0261, 0262, 0263); .05 valycheck-store 9 (TASK-0279 to 0287); .06 valycheck-web 8 (TASK-0288 high, 0289 to 0295). Two high: TASK-0236 (forwarder drops a transition on a store read error) and TASK-0288 (status pages and receivers are start-of-process snapshots that a SIGHUP never reaches). TASK-0249 touches the plan decision of 2026-11-29 on route-position group keys. TASK-0244 and TASK-0245 both propose a secret newtype and may belong in one wave.
<!-- SECTION:NOTES:END -->
