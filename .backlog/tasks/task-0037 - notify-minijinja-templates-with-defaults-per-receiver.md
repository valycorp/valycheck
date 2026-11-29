---
id: TASK-0037
title: 'notify: minijinja templates with defaults per receiver'
status: Done
assignee: []
created_date: '2026-11-28 20:48'
updated_date: '2026-11-29 12:24'
labels:
  - phase-3
  - notify
dependencies:
  - TASK-0035
parent_task_id: 'TASK-0004'
modified_files:
  - crates/notify/src/template.rs
priority: medium
ordinal: 1000
dedup_key: 'plan-p3-tmpl'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
minijinja environment with default subject/body per receiver kind; user overrides in receiver config. Template context mirrors Alertmanager's (status, alerts, commonLabels, externalURL = VALYCHECK_BASE_URL). Templates validated at config load.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Default templates snapshot-tested
- [x] #2 Broken user template fails config validation

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Done in crates/notify/src/template.rs. Template validation runs in Template's TryFrom<String> (deserialization of [[receiver]]), so FileConfig::parse/load rejects a broken template. Deviation: the webhook kind's default body is Alertmanager's webhook JSON serialized from the Context (not a jinja template); `body` replaces it. Only email has a subject. generatorURL is externalURL until monitor pages have stable URLs.
<!-- SECTION:NOTES:END -->
