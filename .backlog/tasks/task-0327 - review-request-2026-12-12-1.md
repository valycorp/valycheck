---
id: TASK-0327
title: 'review-request-2026-12-12-1'
status: Done
assignee: []
created_date: '2026-12-12 17:23'
updated_date: '2026-12-12 17:32'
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

1. List the subtasks still to run: `ops backlog task list --parent TASK-0327 --status "To Do" --plain`.
2. Mark this task started: `ops backlog task edit TASK-0327 -s "In Progress" --plain`.
3. Spawn one subagent per listed subtask, **at most 4 at a time**; start the next one as soon as one returns. Give each the prompt: "Run a formal review with the `code-review-rust` skill against `<path>` (`<name>`). Tracking task: `<subtask-id>`." — the subtask's description has its name, path and id. The skill links its findings to the tracking task and marks the subtask Done.
4. Wait for every subagent to return. Never end the turn with one still running.
5. Check the result: `ops backlog task list --parent TASK-0327 --plain`. Rerun a subtask that is not Done once; if it fails again, leave it open and record why.
6. Close this task with `ops backlog task edit TASK-0327 -s Done --append-notes "<subtasks run, findings filed per subtask>" --plain` — only when every subtask is Done. Otherwise append the same note and leave it In Progress.
7. Print `ops backlog task list --status Triage --plain` and stop. Grouping the findings into waves (`code-review-triage`) is a separate step.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
6 subtasks run, 32 findings filed in Triage: .01 valycheck root 4 (TASK-0334..0337); .02 checks 5 (TASK-0338..0342); .03 core 6 (TASK-0328..0333); .04 notify 7 (TASK-0343..0349); .05 store 4 (TASK-0356..0359); .06 web 6 (TASK-0350..0355).
<!-- SECTION:NOTES:END -->
