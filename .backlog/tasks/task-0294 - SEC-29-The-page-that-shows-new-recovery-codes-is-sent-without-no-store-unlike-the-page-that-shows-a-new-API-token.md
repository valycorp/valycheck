---
id: TASK-0294
title: 'SEC-29: The page that shows new recovery codes is sent without no-store, unlike the page that shows a new API token'
status: To Do
assignee: []
created_date: '2026-12-05 20:21'
updated_date: '2026-12-05 20:30'
labels:
  - code-review-rust
  - security
dependencies: []
parent_task_id: 'TASK-0308'
modified_files:
  - crates/web/src/auth/second_factor.rs
  - crates/web/src/views/account.rs
  - crates/web/src/tokens.rs
  - crates/web/src/views/layout.rs
priority: low
ordinal: 1000
dedup_key: 'SEC-29:crates/web/src/auth/second_factor.rs:confirm'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/web/src/auth/second_factor.rs:249` (`confirm`), `crates/web/src/auth/second_factor.rs:319` (`regenerate`), the page itself at `crates/web/src/views/account.rs:110` (`recovery_codes`); the counterpart at `crates/web/src/tokens.rs:190` (`show`)

**What**: `confirm` and `regenerate` answer with `views::account::recovery_codes(&codes).into_response()`: a POST response that carries all ten recovery codes in the clear, with no `Cache-Control` header. The page tells the admin "They are not shown again."

The API tokens page is the same shape, a POST response that shows a credential once, and it sets `Cache-Control: no-store` on purpose: `show` (`tokens.rs:190`) does, with the comment "The page, answered with status. It never goes to a cache: it may show a token in the clear", and `plans/PLAN.md` records "Responses are `no-store`" for tokens. The JSON API does the same (`crates/web/src/api.rs:121`). The recovery codes page was left out.

Effect: a response to a POST is not kept by a shared cache without explicit freshness info, so the exposure is the browser's own copies: the session history, where the Back button from `/account` brings the ten codes back for as long as the tab lives, and whatever the browser's back-forward cache keeps. `no-store` is what keeps a page out of most of those; it is the default the rest of the crate chose for this kind of response.

Rule note: SEC-29 (secure defaults) is the closest rule in the review's set; nothing in it names response caching directly. The anchor is the crate's own rule for the tokens page, which this response breaks.

**Fix direction**: one small helper in `views` (for example `views::no_store(markup)` or a `private` wrapper next to `page`) that sets `Cache-Control: no-store`, used by the tokens page, the recovery codes page and, if wanted, the account page while a key is being enrolled and the edit page that shows a push URL with its token. Add the header to the existing account tests.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 The response of POST /account/totp/confirm and of POST /account/totp/recovery carries Cache-Control: no-store.
- [ ] #2 The header is set by one helper shared with the tokens page, not written per handler.
- [ ] #3 A test in the second factor tests asserts the header on both responses, as the tokens tests do for a created token.
<!-- AC:END -->
