---
id: TASK-0053
title: 'Docker image'
status: To Do
assignee: []
created_date: '2026-11-28 20:48'
labels:
  - phase-6
  - ops
dependencies:
  - TASK-0027
parent_task_id: 'TASK-0007'
modified_files: []
priority: medium
ordinal: 1000
dedup_key: 'plan-p6-docker'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Multi-stage build, static-ish or distroless runtime, non-root, `/data` volume, healthcheck on /healthz, ping permissions documented (ping_group_range or CAP_NET_RAW). CI builds it; publishing to GHCR decided separately.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Image builds in CI and the container serves /healthz
- [ ] #2 Trivy scan (`ops sec`) clean
<!-- AC:END -->
