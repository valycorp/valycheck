---
id: TASK-0291
title: 'PERF-19: Every request authenticated with an API token writes last_used_at, a database write per API call and per metrics scrape'
status: To Do
assignee: []
created_date: '2026-12-05 20:19'
updated_date: '2026-12-05 20:30'
labels:
  - code-review-rust
  - performance
dependencies: []
parent_task_id: 'TASK-0307'
modified_files:
  - crates/web/src/tokens.rs
  - crates/web/src/api.rs
priority: low
ordinal: 1000
dedup_key: 'PERF-19:crates/web/src/tokens.rs:authorize'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/web/src/tokens.rs:122` (`authorize`); reached from `crates/web/src/api.rs:142` (`ReadAccess`, every `/api/v1` request) and `crates/web/src/metrics.rs:355` (`refuse`, each `/metrics` or `/metrics/monitors` scrape that carries an API token)

**What**: `authorize` ends with `store.touch_token(token.id, Timestamp::now())`, whose statement is `UPDATE api_tokens SET last_used_at = $1 WHERE id = $2 AND (last_used_at IS NULL OR last_used_at < $1)` (`crates/store/src/tokens.rs:216`). The condition is true on every call, since time moved, so every authenticated API request and every scrape with an API token is one more write transaction on the single SQLite file.

`last_used_at` is shown on the tokens page to the minute. Nothing reads it for a decision.

**Why it matters**: this is telemetry on a hot path that the caller cannot turn off (PERF-19). A dashboard or script polling `/api/v1/monitors` once a second turns the token table into a write per second, on the same file and the same pool of ten connections the scheduler writes beats and rollups to. The list module already bounds its reads to leave connections to the scheduler's writes; this write is unbounded. With `VALYCHECK_METRICS_TOKEN` set, Prometheus takes the `same_token` path and writes nothing; the write happens when the scrape uses an API token with the `metrics` scope instead.

**Fix direction**: record last use in memory and write it at most once per interval per token (for example a `Mutex<HashMap<i64, Instant>>` in the state, flushed when the interval has passed), or otherwise than per request. The page shows minutes, so an interval of a minute or more loses nothing visible.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 A token's last_used_at is written to the store at most once per interval (a minute or longer), however many authenticated requests arrive within it.
- [ ] #2 A test makes N authenticated requests within the interval and checks the store saw one touch (or that only the first changes last_used_at), then one more after the interval and checks it is written again.
- [ ] #3 Recording last use cannot change whether a token is accepted: the scope check comes first, and a store failure on a deferred, periodic write is logged and does not fail the request it was triggered from.
- [ ] #4 The module doc of tokens.rs describes when last use is recorded.

<!-- AC:END -->
