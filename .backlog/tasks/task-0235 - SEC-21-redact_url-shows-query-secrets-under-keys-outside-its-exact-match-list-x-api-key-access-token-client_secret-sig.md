---
id: TASK-0235
title: 'SEC-21: redact_url shows query secrets under keys outside its exact-match list (x-api-key, access-token, client_secret, sig)'
status: Done
assignee: []
created_date: '2026-12-05 20:07'
updated_date: '2026-12-06 10:08'
labels:
  - code-review-rust
  - security
dependencies: []
parent_task_id: 'TASK-0299'
modified_files:
  - crates/core/src/check/redact.rs
priority: medium
ordinal: 1000
dedup_key: 'SEC-21:crates/core/src/check/redact.rs:redact_url'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `crates/core/src/check/redact.rs:10` (`SECRET_QUERY_KEYS`), `:61` (`redact_query`), `:76` (`secret_key`)

**What**: `redact_url` hides a query parameter's value only when its key equals one of the eight names in `SECRET_QUERY_KEYS` (`password`, `token`, `access_token`, `api_key`, `apikey`, `key`, `secret`, `auth`), matched exactly after case folding and percent-decoding. A credential under any other key is shown as written, and so reaches every `Debug` impl and every `url_scheme` rule error that goes through `redact_url`:

- `redact_url("https://h/health?x-api-key=s3cret")` returns the URL unchanged
- same for `?access-token=`, `?auth_token=`, `?private_token=`, `?client_secret=`, `?sig=`, `?signature=`, `?pwd=`

The misses fall in three groups: hyphen for underscore (`x-api-key`, `access-token`), a longer name that contains a listed one (`client_secret`, `private_key`), and abbreviations (`pwd`, `sig`).

**Why it matters**: `Debug` is the crate's declared safe way to print a check (`HttpCheck`, `WebSocketCheck`, `MqttCheck`, `DatabaseCheck` and `RedisCheck` docs all say their URL "shows as `redact_url` does"), and `url_scheme` puts the redacted URL into the `RuleError` shown for a bad check. Headers get the conservative treatment (`header_names` shows every value as `***`); the query string gets a list of names that cannot be complete. This extends TASK-0103, which established the list; the list fixed the keys named there and left the shape of the problem.

**Tradeoff to decide**: redacting every query value (keep the key names, as headers do) closes the class and costs the ability to tell `?v=2` from `?team=a` in Debug output. Keeping a list and matching normalised key forms (hyphen and underscore alike, listed names as a suffix) keeps that and stays a list.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 redact_url("https://h/health?x-api-key=s3cret") no longer contains s3cret; the same holds for access-token, auth_token, client_secret, sig and pwd
- [x] #2 Either every query value is redacted, or the key match tolerates hyphens for underscores and listed names as a suffix; the docs of redact_url and SECRET_QUERY_KEYS state which
- [x] #3 A test table in check/redact.rs covers the three miss groups (hyphenated, suffixed, abbreviated) for Debug output of HttpCheck and WebSocketCheck and for the url_scheme rule error

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
TASK-0299: redact_url now hides the value of every query parameter whose key, read as URL parsers read it and folded to lowercase ASCII letters and digits, *contains* a word of SECRET_QUERY_KEYS (pass, pwd, secret, token, key, auth, sig, credential, session, jwt). This is a superset of the suffix-match option and leans to over-redacting (monkey, author, design match too); non-secret values such as ?v=2 still show. A matched key is shown as written when it is plain ASCII letters/digits/-/_/. and as *** otherwise (an escaped key may hide text). Docs of redact_url and SECRET_QUERY_KEYS say so. Tests: MISSED_KEYS table in check/redact.rs (hyphenated, suffixed, abbreviated) through redact_url, HttpCheck and WebSocketCheck Debug, and the url_scheme rule error. Existing expectations for escaped keys (%70assword, pass\tword) and passwords/tokens/keys updated to the new contract, including one assertion in check/database.rs.
<!-- SECTION:NOTES:END -->
