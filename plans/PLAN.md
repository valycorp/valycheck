# valycheck: plan

Status: draft, 2026-11-28 (aligned with the backlog the same day).

valycheck is a self-hosted uptime monitor in Rust. Uptime Kuma is its inspiration: a reference
for which features are worth having. It is **not** a compatibility target, so there is no shared
DB schema, Socket.IO protocol, frontend or `UPTIME_KUMA_*` config. No Kuma code is copied,
and the README credits it as inspiration.

## Principles

1. **One language.** Rust end to end, so no Node toolchain, no SPA build and no WASM.
2. **Low cognitive load.** Few crates, few concepts, and boring dependencies. When unsure, pick the
   idiomatic Rust construct over a feature.
3. **Types carry the rules.** Check kinds and health states are enums, not `type: string` + nullable
   columns. Configuration is parsed into types once, at the edge.
4. **Single binary, single file of state.** `valycheck` + one SQLite file. Postgres is a later option, not
   a day-one abstraction.

## Architecture

```
                ┌─────────── valycheck (one binary) ────────────┐
 browser ──────▶│ web: axum + maud (HTML) + htmx + SSE          │
                │        │ reads/writes                         │
                │        ▼                                      │
                │ store: sqlx/SQLite (monitors, beats, rollups) │
                │        ▲ appends beats                        │
                │ scheduler: one tokio task per monitor ──────▶ │ checks (http, tcp, dns, …)
                │        │ state transitions                    │
                │        ▼                                      │
                │ notify: Notifier trait (webhook, smtp, ntfy…) │
                └───────────────────────────────────────────────┘
```

### Frontend

Server-rendered HTML with **maud**: a compile-checked Rust `html!` macro, so templates are
ordinary Rust functions taking typed values. Add **htmx** for forms and partial updates, and
**Server-Sent Events** (axum `Sse`) for live heartbeats. Charts (uptime bars, response-time
sparklines) are SVG rendered on the server. Static assets (htmx.min.js, theme.js, Basecoat's
stylesheet and valycheck's own) are embedded in the binary with `rust-embed`. The JavaScript
is limited to the vendored htmx file and the theme script (decision of 2026-12-05).

Why not Leptos/Dioxus: they're full-Rust too, but they bring a WASM build, hydration and a
reactive model. That's more to hold in your head than an uptime dashboard needs. If it ever
outgrows server-rendered HTML, the axum handlers stay and the views change.

### Domain (`crates/core`, pure, no I/O)

```rust
pub struct Monitor { id: MonitorId, name: String, interval: Interval, retries: u8, labels: Labels, source: Source, check: Check }

pub enum Source { File, Ui }   // File monitors are read-only in the UI

pub enum Check {
    Http(HttpCheck),   // method, url, headers, timeout, tls policy, assertions
    Tcp(TcpCheck),     // host, port
    Dns(DnsCheck),     // name, record type, resolver, expected
    Ping(PingCheck),   // host, count
    Push(PushCheck),   // token, grace period: passive, the scheduler waits
}

pub enum Assertion {   // Kuma's http / keyword / json-query / conditions collapse into this
    Status(StatusRange),
    BodyContains { text: String, negate: bool },
    JsonPointer { pointer: String, op: Cmp, value: serde_json::Value },
    ResponseTime { max: Duration },
    CertExpiresAfter { days: u16 },
}

pub enum Health { Up, Down, Pending { attempt: u8 }, Maintenance, Paused }

/// The heart of it: a pure state machine, unit- and property-tested.
pub fn step(prev: Health, outcome: &Outcome, retries: u8, at: Timestamp) -> (Health, Option<Transition>);
```

The `step` function holds all of the retry, pending and important-beat logic in one place.
A `Transition` (e.g. Up→Down) is the only thing that triggers notifications. Monitors carry no
list of notifiers: routes pick receivers by matching the monitor's labels (see Alerting).

### Crates

| Crate | Holds | Depends on |
|---|---|---|
| `crates/core` | domain types, `step`, assertions, rollup maths (uptime %, avg/p95) | serde, jiff |
| `crates/checks` | `async fn run(&Check) -> Outcome` per kind (ping prefers unprivileged ICMP sockets, falls back to `CAP_NET_RAW`) | reqwest (rustls), hickory-resolver, surge-ping, tokio |
| `crates/store` | sqlx SQLite, migrations, repositories, retention + rollups | sqlx |
| `crates/notify` | Alertmanager-style alerting: routes (label matchers) → receivers (`enum Receiver { Email, Webhook, Alertmanager }`), grouping, repeat interval, minijinja templates | reqwest, lettre |
| `crates/web` | axum routes, maud views, SSE, auth, status pages, `/metrics` | axum, maud, tower-sessions, argon2 |
| `valycheck` (root) | binary: config, wiring, scheduler supervisor, graceful shutdown | clap, tracing, tokio-util |

The scheduler lives in the binary crate until it needs to be reused. `crates/web` starts in phase 1 as
a minimal axum server (push endpoint, `/healthz`, both `/metrics` endpoints), and phase 2 adds auth and views to it.

### Config

`clap` derive with `env`, so every flag also reads from `VALYCHECK_*`. The essentials:
`VALYCHECK_DATA_DIR`, `VALYCHECK_LISTEN` (default `127.0.0.1:3001`), `VALYCHECK_LOG`
(tracing filter), `VALYCHECK_BASE_URL` (for links in notifications) and `VALYCHECK_CONFIG`
(path to `valycheck.toml`).

**Monitors-as-code is in the MVP.** `valycheck.toml` declares monitors, receivers and routes,
deserialized straight into the core types with `deny_unknown_fields`, and validated once at
startup (and on SIGHUP reload). Phase 1 parses `[[monitor]]` and reserves `[[receiver]]`/`[[route]]`
so the example below loads, and phase 3 parses and validates those two. Monitors from the file carry `source = File` and are read-only in
the UI. Monitors created in the UI are `source = Ui` and live only in SQLite. Example:

```toml
[[monitor]]
name = "api"
interval = "30s"
retries = 2
labels = { team = "core", env = "prod" }
check = { http = { url = "https://api.example.com/health", assert = [{ status = "2xx" }, { body_contains = "ok" }] } }

[smtp]
host = "smtp.example.com"
from = "valycheck@example.com"

[[receiver]]
name = "oncall-mail"
email = { to = ["ops@example.com"] }

[[route]]
match = { env = "prod" }
receiver = "oncall-mail"
repeat = "4h"
```

### Runtime

- Supervisor owns a `JoinSet` + `CancellationToken`. Each monitor runs
  `loop { tick.await; outcome = checks::run(); store.append(); step(); maybe notify }`.
  An edit in the UI sends `Command::Restart(id)` over an mpsc channel. Shared mutable state is
  limited to the store pool and a `broadcast` channel the SSE handlers subscribe to.
- Beats stay raw for `VALYCHECK_RETENTION` (default 30d) and roll up minutely → hourly → daily, the
  same idea as Kuma's `stat_*` tables, so charts never scan raw beats. The rollup and retention jobs
  are therefore part of phase 1, ahead of the phase-2 charts.

### Alerting and Prometheus (decided 2026-11-28)

Two Prometheus-format endpoints, kept apart so each has a clear meaning:

- `/metrics` is about **valycheck itself**: check durations, scheduler lag, store latency, HTTP
  requests, and notification send results.
- `/metrics/monitors` is about **what is monitored**, one series set per monitor, labelled
  `monitor`, `kind` and the user's own labels: `valycheck_monitor_up` (0/1),
  `valycheck_monitor_health` (enum as label), `valycheck_monitor_response_seconds`,
  `valycheck_monitor_cert_expiry_timestamp_seconds`, and `valycheck_monitor_last_check_timestamp_seconds`.
  An existing Prometheus + Alertmanager can scrape this and alert on its own, with no valycheck
  notifications involved.

Built-in notifications copy **Alertmanager's model**, scaled down:

- A `Transition` from `core::step` becomes an `Alert { labels, state: Firing|Resolved, started_at, … }`.
- **Routes** match on labels (first match wins, `continue = true` to fall through) and pick a
  **receiver**. They also carry `group_by`, `group_wait` and `repeat`.
- A **receiver** is a provider: `Email` (lettre SMTP), `Webhook` (Alertmanager-compatible JSON
  body, so existing webhook consumers work), and `Alertmanager` (POST to an external
  Alertmanager's `/api/v2/alerts`, which hands routing over to it entirely).
- Templates use minijinja, with a default subject and body per receiver kind.
- The web UI is the primary channel: an alerts page (firing / resolved / history) fed by the same
  `Alert` stream over SSE. Receivers are optional.
- Silences = maintenance windows (phase 6), matched by labels the same way.

### Auth

Single admin account for the MVP: argon2id password, `tower-sessions` cookie on the SQLite store,
CSRF via SameSite=Strict + htmx header check. TOTP and API tokens come later. Push URLs carry their
own random token.

## Phases (most-needed first)

| # | Delivers | Done when |
|---|---|---|
| 0 | Scaffold from event0 conventions (edition 2024, workspace lints, ops, mise, nextest, deny, backlog, AGENTS.md), CI, repo pushed | `ops verify` + `ops qa` green on an empty workspace |
| 1 | **Core loop**: core types + `step` + **all MVP check kinds** (http incl. assertions + TLS expiry, tcp, dns, ping, push) + SQLite store + rollup/retention jobs + scheduler + `valycheck.toml` loading/reload; minimal axum server with push endpoint, `/metrics` and `/metrics/monitors` | Fixture-server tests per kind: up / down / flapping / slow / retries give the expected transitions; metrics snapshot test; retention test over synthetic months of beats |
| 2 | **Dashboard**: login, monitor list with live status (SSE), detail page with beats + uptime bars + sparkline, add/edit/pause/delete | Monitors can be managed from a browser; axum handler tests + a smoke test with a headless client |
| 3 | **Alerting**: alerts page, routes + receivers (email, webhook, alertmanager), grouping/repeat, templates, test-send button, send history | Mock SMTP/HTTP tests assert payloads; a transition fires once, resolves once, repeats on schedule |
| 4 | **More checks**: docker, postgres/mysql/redis probes, mqtt, websocket, smtp, snmp, … ("all": ordered by demand) | Each kind has fixture or testcontainers tests |
| 5 | **Public**: status pages, badges (SVG) | Snapshot tests (insta) of rendered HTML/SVG |
| 6 | **Operations**: maintenance windows (= silences), tags, groups, backup (SQLite `VACUUM INTO`), Docker image | DST test for recurring windows; backup passes `integrity_check`; image serves `/healthz` |
| 7 | **Breadth**: further notifiers by demand (slack/discord/telegram/ntfy/…), TOTP, API tokens, optional Postgres store. Further check kinds are tracked under phase 4 | Per item |

## Explicitly not doing

- Being compatible with Kuma's DB, API, Socket.IO or config.
- Porting all of Kuma's 114 notifiers and ~30 monitor types. Breadth grows by demand (phase 7).
- Multi-user / RBAC before there's a need.

## Decisions

- 2026-11-28: all check kinds wanted; the MVP set is in phase 1, the rest in phase 4.
- 2026-11-28: notifications follow Alertmanager's model (routes → receivers). Email first, the web UI
  is the main channel, and Prometheus endpoints are split into `/metrics` (self) and `/metrics/monitors`.
- 2026-11-28: monitors-as-code (`valycheck.toml`) is in the MVP.
- 2026-11-28: licence Apache-2.0. The README credits Uptime Kuma and Alertmanager as inspiration.
- 2026-11-28: plan aligned with the backlog. `Monitor` gains `labels` + `source` and drops `notify`
  (routing is label-based). Rollup/retention jobs and a minimal web server move into phase 1. The
  duplicates are removed: `/metrics` now appears only in phase 1, and the extra check kinds only in phase 4.
- 2026-11-28: work is tracked as `ops backlog` tasks (TASK-0001…0056): one parent task per phase,
  with dependencies set so independent work runs in parallel.
- 2026-11-28: core types landed. Every duration is one `Interval` type (a positive `std::time::Duration`)
  parsed with jiff's friendly format (`"30s"`, `"500ms"`, `"1h30m"`), since jiff is core's time crate
  anyway (`Beat` timestamps). `BodyContains { text, negate }` became two assertions, `body_contains` and
  `body_not_contains`, so the plan's `{ body_contains = "ok" }` stays a one-liner. A file monitor's id is its name.
- 2026-11-28: core logic landed. `step` takes the beat's `at: Timestamp`, since `Transition { from, to, at }` needs a
  time and `Outcome` carries none. A transition is a change of health *kind* (Up, Pending, Down); a retry that only
  raises the pending attempt is not one. Alerts fire on a transition to Down and resolve on one from Down, so a
  monitor recovering while pending notifies nobody. Maintenance and Paused ignore outcomes; the caller sets them, and
  a monitor leaving either starts again from Up. Rollup uptime counts check verdicts (a pending failure is down) and
  excludes beats in maintenance or paused; latency stats cover up beats only; p95 comes from a fixed 2^(1/4)-step
  histogram per bucket (1 ms to ~65.5 s), merged by adding counts, which within that range overstates p95 by at most
  19%; latencies under 1 ms report 1 ms and those beyond ~65.5 s report ~65.5 s.
- 2026-11-28: the store uses runtime-checked `sqlx::query` throughout, not the `query!` macros, so builds and CI
  need no `DATABASE_URL` and no committed `.sqlx` data; repository tests against a migrated temp database
  check every query instead. Migrations are embedded with `sqlx::migrate!`. `Check` and `labels` are stored as
  JSON; a `Health` is two columns (`health` text plus `attempt`, non-zero only for `pending`, enforced by a
  `CHECK`). Times and durations are integer microseconds. Tables are `STRICT`.
- 2026-11-29: HTTP check. A check with no assertions asserts `status = "2xx"`; any explicit list replaces that
  default. reqwest runs on rustls with the ring provider (installed as the process default when none is), so the
  binary and later reqwest users (notify) should use ring too. Each run opens a fresh connection (no idle pool) so
  the TLS certificate is seen every time; the body read stops at 1 MiB and assertions see only that much. The leaf
  certificate's not_after is parsed with x509-cert.
- 2026-11-29: rollups landed (migration 0002). The rollup tables now mirror core's `Rollup` (`up`, `down`, `excluded`,
  `latency_total_us`, `latency` = JSON array of histogram counts) instead of per-health counts. Each level (minutely,
  hourly, daily; UTC-aligned) has a watermark in `rollup_watermarks`; a run fills each level up to what the level below
  finished, minutes only once they are 5 minutes old (a beat stored later stays raw and is missing from rollups), in
  transactions of 60 buckets that each advance the watermark. Pruning never deletes what is not yet rolled up; besides
  raw beats past `VALYCHECK_RETENTION` it drops minutely buckets after 2 days and hourly after 32 days (as Kuma does);
  daily buckets are kept. Charts: 24h reads minutely, 7d and 30d hourly, 1y daily, so the newest hour (7d/30d) or day
  (1y) is not yet charted.
- 2026-11-29: alert model and routing config landed (`crates/notify`). An alert's labels are the monitor's own plus
  `alertname` (`MonitorDown`), `monitor` and `kind`, which monitors may not set themselves; its fingerprint is
  Prometheus/Alertmanager's (64-bit FNV-1a over the sorted labels with `0xff` separators), so it is stable across
  restarts and equals what Alertmanager computes. Routes take `match = { k = "v" }` (equality, as in the example) and
  `matchers = ["k != v"]`; regex matchers are left out until needed. Child routes nest as `[[route.routes]]` and
  inherit receiver, `group_by` and timings; defaults follow Alertmanager (`group_wait` 30s, `group_interval` 5m,
  `repeat` 4h) except `group_by`, which defaults to `["alertname", "monitor"]`. An alert no route matches reaches no
  receiver (web UI only); a route with no matchers is the catch-all.
- 2026-11-29: auth landed (single admin). Sessions use `tower-sessions-sqlx-store` rather than a hand-written
  `SessionStore`: it is maintained with tower-sessions and is on sqlx 0.9 like the store, so sessions share the store's
  pool and its one bundled SQLite. Its `tower_sessions` table comes from store migration 0003 (with the `admin` table),
  not from `SqliteStore::migrate`. First-run setup is a `/setup` page that exists only while there is no admin; the
  `valycheck admin set-password` subcommand waits for the binary wiring, as the binary does not open the store yet.
  CSRF is `SameSite=Strict` plus, on every mutating request, `HX-Request: true` or an `Origin` matching `Host`
  (`/push/*` exempt). Logins are limited to 5 failures per client address per 15-minute window, in memory. The cookie
  is `Secure` unless `AuthConfig::secure_cookie` is off, and a session ends after 7 idle days. `/metrics*` stays open
  (fine on the default localhost bind); its later protection is an optional bearer token checked by the metrics
  handlers, since Prometheus sends `Authorization: Bearer` and keeps no cookie.
- 2026-11-29: scheduler landed. Both the check runner and the storage the scheduler uses are traits (`Runner`,
  `Repo`, implemented by `Checks` and `Store`), so tests run under a paused clock with no network and no SQLite
  thread for the clock to race. `Command::Add` carries the monitor; `Restart(id)` re-reads it from the store. Events
  are `State` (on task start), `Beat` and `Transition`. A file monitor removed from `valycheck.toml` (at startup or
  on SIGHUP) is not deleted: its task stops and the store keeps its row, beats and rollups with its health set to
  Paused. When the same name comes back, the upsert by name keeps the id, the health goes back to Up (as when leaving
  Paused in `step`) and the task starts again with the old history. At startup a Paused file monitor counts as absent
  from the store, so one that returns unchanged is revived too; until the UI can pause file monitors, Paused on a file
  monitor means "not in the config". Deleting such orphans is a UI action (TASK-0033). Logging is `tracing` with `tracing-subscriber` (fmt,
  env-filter) driven by `VALYCHECK_LOG`.
- 2026-11-29: metrics landed (`prometheus-client`, one registry per `Metrics`, no global one; Prometheus text
  format 0.0.4). `valycheck_web::Metrics` is shared by the scheduler (`Scheduler::with_metrics`) and the web server
  (`AppState::with_metrics`); the store is not instrumented itself, its callers time their queries
  (`valycheck_store_query_duration_seconds{query}`). HTTP metrics are labelled by the matched route pattern, never the
  raw path. `/metrics/monitors` is built per scrape from the store: `valycheck_monitor_up` is the latest check's
  verdict (absent before the first), `health{state}` the current health (a monitor with no stored health counts as up,
  as the scheduler starts it), and response time and certificate expiry come from the latest beat only. User label
  names are sanitized to the Prometheus charset (`label_name` in core: other characters become `_`, a leading digit
  gets a `_` prefix). The reserved label names move to core (`RESERVED_LABELS`: `alertname`, `kind`, `monitor`,
  `state`), and `check_labels` rejects a reserved name, a `__` prefix or two labels sanitizing to the same name.
- 2026-11-29: monitor management in the UI. Forms post as plain same-origin HTML forms (`/monitors/new`,
  `/monitors/{id}/edit`, `/monitors/{id}/{pause,resume,delete}`); htmx only adds assertion rows and confirms a
  delete. A form parses through the core types plus `Monitor::check_rules` (minimum interval 1s, then
  `check_labels`), which `valycheck.toml` now applies too, so core's `RESERVED_LABELS` is the one list of reserved
  names (notify's copy is gone; a notify test checks every label an alert sets is in it). A UI monitor's id is
  `ui-` plus 16 random hex digits; a push token is 256 random bits as hex, made on create and kept on edit (getrandom,
  already in the tree via argon2). The web reaches the scheduler through
  `valycheck_web::MonitorControl` (add / restart / remove), implemented by the binary's `Handle`. Only UI monitors
  can be paused: Paused on a file monitor keeps meaning "left the config", so no second marker is needed. Every
  change to a file monitor is refused with 403, except deleting one that has left the config (Paused).
  Pausing is `set_state(Paused)` then a restart; a beat already in flight when the pause lands can overwrite the
  state, the same race the config sync's pause of removed file monitors has.
- 2026-11-29: alert dispatch landed (`valycheck_notify::Dispatcher`, store migration 0004). It follows Alertmanager:
  one group per route and `group_by` values (key `<route path>:{label="value",...}`); a group first flushes
  `group_wait` after its oldest alert started (so alerts restored after a restart flush at once), then every
  `group_interval`. Each flush compares the group with the receiver's last successful send (the fingerprints it
  reported firing and resolved): a new firing or newly resolved alert sends; nothing firing sends only if the last
  send still said firing; otherwise it repeats once `repeat` has passed, so repeats land on the first flush after
  it. Resolved alerts leave a group after a successful flush; a failed send is logged with its error and retried on
  the next flush. The store keeps every alert episode (`alerts`, at most one open per fingerprint) and every send
  attempt (`notifications`); on start the dispatcher restores the open alerts, each group's last successful send and
  the resolved alerts still reported firing there, so a restart sends nothing twice. Sends run one at a time in the
  dispatcher task. Time is a `Clock` (wall time at start plus tokio's elapsed time) and storage a trait
  (`AlertStore`), so tests run under a paused clock with an in-memory store, as the scheduler's do. A monitor that
  enters maintenance, is paused or is removed is resolved with `DispatchHandle::resolve`, since no transition
  says so. The notification log is not pruned yet.
- 2026-11-29: notification templates landed (minijinja 3, no default features: `builtins`, `debug`, `json` for
  `tojson`, `serde`). The context is Alertmanager's template data with its names (`status`, `receiver`, `alerts`
  with `startsAt`/`endsAt`/`generatorURL`/`fingerprint`, `groupLabels`, `commonLabels`, `commonAnnotations`,
  `externalURL` = `VALYCHECK_BASE_URL`, `groupKey`), and serialized it is exactly Alertmanager's webhook body
  (version 4). Email gets a default `subject` and `body` (plain text); a webhook's default body is that JSON, not a
  template, and `body` overrides it (so non-Alertmanager webhooks can be fed); the Alertmanager receiver takes no
  templates. A user template is compiled and rendered against a sample notification when the config loads.
- 2026-11-29: binary wired (`src/app.rs`). One `Metrics` is shared by the scheduler and the web server; the web
  state gets the scheduler's event broadcast (`Handle::events`), push inboxes and `MonitorControl`. Rollup then prune
  run at startup and every minute (`src/jobs.rs`), each cut short safely on shutdown. New settings:
  `VALYCHECK_SECURE_COOKIE` (default true) and `VALYCHECK_METRICS_TOKEN` (optional bearer token on both metrics
  endpoints, compared in constant time; without it they stay open). With `VALYCHECK_BASE_URL` set, the CSRF check also
  accepts an `Origin` equal to the base URL's origin, so plain form posts work behind a proxy that rewrites `Host`.
  `valycheck admin set-password [--username]` reads the password as one line from stdin (shown as typed on a terminal:
  no tty dependency), applies the setup page's rules, replaces the admin and deletes every session. The binary installs
  rustls' ring provider at startup and logs `listening server.address=<addr>`, so `--listen 127.0.0.1:0` works. End-to-end
  tests (`tests/e2e`) run the real binary per check kind with 1-second monitors against local fixtures and read the
  store (its database file) and the event stream (the logged transitions); ping is skipped where no ICMP socket is
  allowed and has no failure fixture, and TCP has no slow case (a connect cannot be slowed short of its 10s timeout).
- 2026-11-29: email receiver landed (lettre 0.11, no default features: `builder`, `smtp-transport`, `tokio1-rustls`,
  `ring`, `rustls-platform-verifier`, so no native-tls and the verifier reqwest already brings). The SMTP server is one
  global `[smtp]` table (`valycheck_notify::Smtp`: `host`, `port`, `tls` = `starttls` (default) | `tls` | `none`,
  `from`, optional `username` with `password` or `password_env`), not fields on each receiver, as Alertmanager's global
  `smtp_*` settings: a receiver stays `email = { to = [...] }`. The default port follows `tls` (587, 465, 25).
  STARTTLS is required, never opportunistic. A `password_env` is read once, when the `Mailer` is built, so a missing
  variable fails at startup. Mail is `multipart/alternative`: the plain-text `body` plus an HTML part from a new
  `html` template (default `DEFAULT_EMAIL_HTML`), rendered with minijinja's HTML auto-escaping. `EmailNotifier` is the
  dispatcher's `Notifier` for the email receivers only; the binary composes it with the other receivers' notifiers.
  Recipients are checked with lettre's address parser when the config loads; each send opens its own connection.
- 2026-11-29: webhook and Alertmanager receivers landed (`WebhookNotifier`, `AlertmanagerNotifier`, each a `Notifier`
  for one receiver; reqwest on rustls/ring with one shared client). Both take `timeout` (10s) and `retries` (2, at most
  5; only a transport error, 5xx or 429 is retried, after 1s, then 2s, ...); redirects are not followed, so a 3xx is a
  failed send like any non-2xx, whose status and the first 256 characters of the body are the logged error. A webhook
  also takes `headers` (validated at load, values never printed) and `basic_auth = { username, password }`, which
  replaces an `Authorization` header; secrets sit in the TOML for now (no `*_env`). The Alertmanager receiver posts
  `postableAlert`s; a firing alert's `endsAt` is the send time plus `ends_after` (default 5h, above the default
  4h `repeat`), as Prometheus does, so Alertmanager neither resolves it between repeats (its `resolve_timeout` when
  `endsAt` is missing) nor keeps it firing forever once valycheck stops sending. `generatorURL` is left out when
  `VALYCHECK_BASE_URL` is unset.
- 2026-11-29: public status pages landed. They are declared in `valycheck.toml` as `[[status_page]]` (`slug`,
  `title`, optional `description`, `matchers`) and served at `/status/<slug>` with no login; no UI editing yet.
  `crates/web` now depends on `crates/notify` to reuse its `Matcher` (same syntax as routes' `matchers`), rather
  than a second matcher in core. A page matches monitor labels only (a matcher on a reserved label is rejected, as
  monitors never carry one); no matchers selects every monitor. Slugs are 1 to 64 of `[a-z0-9-]`, unique per file.
  A page shows only name, health (pending reads "Degraded"), 24-hour uptime and hourly uptime bars, through a view
  type (`views::status::Entry`) that has no field for ids, labels, check targets or latency. The overall state ranks
  down (all: major outage, some: partial) over pending (degraded) over maintenance; paused and unchecked monitors do
  not count. The page has its own layout without the dashboard navigation or scripts and refreshes every 60 s.
- 2026-11-29: alerting is wired into the binary (`src/app/alerting.rs`). A config with an email receiver and no
  `[smtp]` table is rejected; the mailer is built at startup (`password_env` read then, and again on a reload only
  when `[smtp]` changed). One notifier routes each notification by receiver name and counts it in
  `valycheck_notifications_total`. Scheduler transitions go to the dispatcher with the monitor as stored; a monitor
  that starts paused or in maintenance, leaves the file on reload, or is deleted in the UI has its open alert
  resolved (`DispatchHandle::resolve` now returns once the resolution is stored, so a delete cannot race the
  cascade). SIGHUP reloads receivers and routes live: `DispatchHandle::set_routes` regroups the open alerts and the
  resolved ones not yet notified under the new routes. A group whose key and receiver are unchanged keeps its log
  and is not notified again; a receiver that gains a group is notified at once (its alerts are older than
  `group_wait`); a receiver that loses a group is not told it resolved, as with Alertmanager's reload.
- 2026-11-29: backups landed. `Store::backup(dest)` runs `VACUUM INTO` on a `<dest>.partial` file beside `dest` and
  renames it into place, refusing an existing `dest` (`Error::Backup`); writers keep going while it runs.
  `valycheck backup <path>` copies the database in the data dir (and fails, creating nothing, when there is none).
  Scheduled backups are off by default: `VALYCHECK_BACKUP_INTERVAL` (at least `1m`, so names never collide; the
  first one runs one interval after start) writes `<data_dir>/backups/valycheck-<YYYYMMDDTHHMMSSZ>.db`, then deletes
  all but the newest `VALYCHECK_BACKUP_KEEP` (default 7) such files and any stale `.partial` one; other files in the
  directory are left alone. Restore is manual: stop the server, replace `valycheck.db`, drop its `-wal`/`-shm`.
- 2026-11-29: Docker image landed on Debian slim, not distroless: the `HEALTHCHECK` needs a shell (bash's
  `/dev/tcp` asks `/healthz`; no curl, no healthcheck mode in the binary) and TLS needs `ca-certificates`. The
  build pins `rust:<mise version>-slim-trixie` and `debian:trixie-slim` by digest and runs `apt-get upgrade` for
  security fixes newer than the digest. It runs as uid 10001 with `/data` as a volume. Ping relies on
  `net.ipv4.ping_group_range` (Docker and Podman open it in containers by default), since a non-root process does not
  get `CAP_NET_RAW` from `--cap-add`. CI (`docker.yml`) builds the image without pushing and checks it turns healthy;
  publishing to GHCR is not decided yet.
- 2026-11-29: alerts and receivers pages landed (`/alerts`, `/receivers`). The dispatcher publishes nothing, so the
  web follows a `broadcast::Sender<valycheck_web::AlertChanged>` (`AppState::with_alert_events`) that the binary sends to
  after each stored alert change (e.g. from an `AlertStore` wrapper around `Store`); on each change, and after a lag, the
  page's three sections (firing, the latest 20 resolved, the latest 100 episodes) are re-read from the store and sent
  as SSE events `firing`, `resolved`, `history`. Receivers are listed read-only from `with_receivers`; a webhook or
  Alertmanager URL shows only its scheme and host, since its path, query or userinfo may hold a token. "Send test" goes
  through the web's `TestSender` trait (`with_test_sender`), and each test is logged in the notification log under the
  group key `test` with nothing firing, so it shows in the receiver's send history (latest 10) and never counts as a
  group's last send. Test sends are not counted in `valycheck_notifications_total`.
- 2026-11-29: Postgres, MySQL and Redis checks landed (`check = { postgres | mysql | redis = { url, ... } }`). Each
  takes the driver's connection URL rather than host/port/user fields, so TLS and driver options need no fields of
  their own; Postgres and MySQL share `DatabaseCheck` (`url`, `query` default `SELECT 1`, `timeout` default 10s
  over connect, query and close), Redis has `RedisCheck` (`url`, `timeout`). `Check::check_rules` (applied by
  `Monitor::check_rules`, so by the file and the form) requires the kind's scheme. A URL may hold a password: the
  types' `Debug` and every error show it through `core::redact_url` (`user:***@`), and down reasons never include
  the URL; the UI form and the stored JSON still hold it, like webhook secrets. Postgres and MySQL use sqlx (already
  a dependency) on one fresh connection per run, the query as an unprepared statement; TLS is rustls/ring with the
  system roots (`tls-rustls-ring-native-roots`), and `mysql-rsa` stays off (the `rsa` crate carries an unfixed
  advisory), so MySQL 8's `caching_sha2_password` needs TLS, which the default `ssl-mode=preferred` negotiates.
  Postgres also honours the `PG*` environment variables for what the URL leaves out, as libpq does. Redis speaks
  the few RESP commands it needs (`AUTH`, `SELECT`, `PING`) itself instead of pulling in the `redis` crate; it
  has no TLS (`rediss://` is rejected) until someone needs it. No new crate entered the tree (`url` and
  `percent-encoding` were already in it). Tests against real servers start Docker containers through the `docker`
  CLI (no testcontainers crate and its bollard tree) and are `#[ignore]`d, so `ops test` stays Docker-free;
  `ops qa` runs them via `test-ignored`, so CI covers them. Without Docker they skip, except under `CI`.
- 2026-11-29: a Postgres check's timeout always applies server-side and overrides `statement_timeout` from the URL:
  the check runs `SET statement_timeout = <timeout ms>` on its connection before the query, because dropping the
  connection on a client-side timeout does not cancel the query on the server. The URL's `options` are not parsed
  to keep a `statement_timeout` of their own.
- 2026-11-29: tags and groups on the monitor list (web only). Labels are the tags. `GET /` takes repeatable
  `label=<matcher>` filters in the routes' matcher syntax (notify's `Matcher`; all must hold; an empty one is
  ignored, an invalid one is a 400) and `group=<label name>`: one group per value of that label, monitors without it
  last; absent or empty keeps the grouping by whole label set. Each group heading rolls its monitors up with the
  status pages' `Overall` (paused and unchecked do not count) and shows how many are up; its labels link to the
  view filtered by them. The view lives only in the URL (no saved views). The roll-up is rendered with the page and
  is not live: rows update over SSE, the group pills on the next load.
- 2026-11-29: SVG badges landed. The opt-in is a field on the core `Monitor`, `badges: bool` (default false), so a
  file monitor sets `badges = true` in `valycheck.toml` and a UI monitor ticks "Public badges" in the form; the store
  keeps it in a `monitors.badges` column (migration 0006). It is not tied to status pages: a monitor can have
  badges without being on a page, and the reverse. Badges are addressed by monitor id (a file monitor's id is its
  name; a UI monitor's id is random): `/badge/<id>/status.svg` (current health, labelled with the name; pending reads
  "degraded"), `/badge/<id>/uptime/{24h,7d,30d,1y}.svg` and `/badge/<id>/response.svg` (average latency over 24h),
  read from the rollups like the charts, so they lag as the charts do: 24h and response by a few minutes, 7d
  and 30d by up to the newest hour, 1y by up to the newest day. A monitor without badges, an unknown id
  and an unknown range all answer the same bare `404`, so badges enumerate nothing. Badges are shields.io's flat
  style drawn by a maud view; text widths are estimated per character class of 11px Verdana and fitted with
  `textLength`, so no font metrics are embedded. Responses carry `Cache-Control: max-age=60`,
  `Content-Security-Policy: default-src 'none'` and `nosniff`.
- 2026-11-29: maintenance windows landed (`valycheck_notify::Window`, store migration 0007). A window has a name,
  label `matchers` (route syntax, matched against a monitor's alert labels, so `monitor = api` picks one monitor; none
  covers every monitor) and a schedule: `once = { start, end }` (RFC 3339 with an offset) or `recurring = { at, duration,
  timezone, weekdays }` (local time of day in an IANA zone, every day when `weekdays` is empty, at most a week long).
  A recurring start follows DST: a start inside a spring-forward gap moves forward by the gap, one repeated by
  fall-back is the first; the duration is elapsed time. jiff's `tzdb-bundle-always` embeds the time zone database
  (one small crate, `jiff-tzdb`), so zones resolve the same in the slim image with no zoneinfo. The scheduler checks
  the windows at each beat: a covered monitor moves to `Maintenance` (published as `Event::State`, which resolves its
  open alert in `forward`), its beats emit no transition, and its first beat after the window starts again from Up;
  so a window is entered or left at the monitor's next beat, not at its exact boundary. The dispatcher also mutes
  (keeps open, groups nowhere) an alert that fires while a window covers it, which covers the race at a window's start.
  `[[maintenance]]` tables live in `valycheck.toml` and reload on SIGHUP; the web UI (`/maintenance`) lists them
  read-only and adds or deletes one-off windows only (local start and end in a chosen zone), stored and re-read
  through `valycheck_web::MaintenanceControl`. Not done yet: recurring windows from the UI, editing a window, and
  pruning ended UI windows.
- 2026-11-29: Docker check landed (`check = { docker = { container = "web", host = "unix:///var/run/docker.sock" } }`).
  No bollard: its tree (hyperlocal, serde_with, a generated API model) is far more than one `GET
  /containers/{name}/json` needs. The check speaks HTTP/1.1 itself with hyper's one-connection client
  (`hyper::client::conn::http1`, plus `hyper-util` for the tokio adapter and `http-body-util` for a 1 MiB body
  limit); all three were already in the lock file through reqwest and axum, so no new crate is compiled. `host` is
  written as Docker's `DOCKER_HOST`: `unix:///abs/path` (the default) or `tcp://host:port` as plain HTTP; TLS to the
  daemon is not supported. The container is a `ContainerName` checked in core against Docker's name charset
  (`[a-zA-Z0-9][a-zA-Z0-9_.-]*`, at most 255), so it goes into the request path unescaped and cannot leave it. Up
  means `State.Running` and, with a health check, `Health.Status` `healthy`; `starting` and `unhealthy` are down
  (Kuma shows them pending; here the monitor's `retries` give a starting container its grace). The call shares the
  10 s `DEFAULT_TIMEOUT`; latency is the API round trip. Tests mock the API on a Unix socket (and TCP), no daemon.
- 2026-11-30: SMTP check landed (`check = { smtp = { host = "mail.example.com", port = 25, min_cert_days = 14 } }`).
  `tls` is `starttls` (default), `tls` (SMTPS) or `none`, with the `[smtp]` table's port defaults (587, 465, 25);
  `certificate = "verify" | "insecure"` is the HTTP check's `TlsPolicy` under another key, since `tls` already says
  how the connection is secured. Up means a `220` greeting and a `250` to `EHLO localhost`; with STARTTLS the server
  must offer it, answer `220`, and send nothing more before the handshake (CVE-2011-0411), and `EHLO` is said again
  over TLS. `QUIT` is sent but its reply is not awaited, so a server slow to answer it cannot time a passed check out. One `timeout` (default 10s) covers the whole
  conversation, and latency is all of it. Over TLS the leaf certificate's expiry is always recorded
  (`cert_expires_at`, so `valycheck_monitor_cert_expiry_timestamp_seconds`); `min_cert_days` turns it into a
  verdict through the same rule as the HTTP `cert_expires_after` assertion, now `core::cert_expires_after`, and is
  rejected by `check_rules` without TLS. Certificate expiry is a field rather than an assertion list, since none of
  the other HTTP assertions applies. The check speaks SMTP itself (no lettre on the check side: it hides the reply
  text and the certificate) over `tokio-rustls` on ring, verifying with `rustls-platform-verifier` as reqwest and
  lettre do; both were already in the lock file, so no new crate is compiled. `insecure` accepts any certificate
  but still checks the handshake signatures. No AUTH: the check does not log in. Unit tests run a fixture SMTP
  server (plain, STARTTLS and implicit TLS with an rcgen certificate) in `crates/checks`; the e2e kinds test uses a
  plain-text fixture.
- 2026-11-30: optional Postgres store. `VALYCHECK_DATABASE_URL` (a `postgres://` or `postgresql://` URL,
  `PG*` variables filling in what it leaves out) keeps the store in Postgres; unset keeps the SQLite file in the
  data dir, whose code path and SQL behave as before. The abstraction is an enum over the two sqlx pools inside
  `Store` (no `sqlx::Any`: it cannot carry SQLite's connect options, decodes types loosely and gives
  tower-sessions no concrete pool), with one copy of the SQL in the dialect both speak: `$1`-style parameters
  (sqlx's SQLite driver binds `$N` by number), `ON CONFLICT ... DO UPDATE` instead of `INSERT OR REPLACE`,
  `RETURNING id` instead of `last_insert_rowid`, `firing <> '[]'` instead of `json_array_length`, and the
  monitor list sorted in Rust (byte order, as SQLite's) rather than by a collation. A private `with_pool!` macro
  compiles a method body once per driver; rows decode through a small `Columns` trait both row types implement;
  the rollup steps, which pass a connection between helpers, are compiled per backend by `rollup_steps!`. What
  differs per backend: the schema (`migrations-postgres/` mirrors `migrations/` file for file, BIGINT for every
  integer, BOOLEAN badges, identity ids, JSON kept as TEXT; a test fails when a migration lacks its port), the
  rollup and retention jobs' exclusion (`BEGIN IMMEDIATE` on SQLite, a transaction-level advisory lock on
  Postgres), and the session table (tower-sessions' own `PostgresStore` with its default
  `tower_sessions.session`, created by the migrations; `Store::sessions` returns a `Sessions` enum implementing
  `SessionStore`, which adds `async-trait` as a direct dependency, already in the tree). `valycheck backup` and
  `VALYCHECK_BACKUP_INTERVAL` refuse a Postgres store up front (`Store::backup` returns `Error::Unsupported`);
  the README documents `pg_dump`/`pg_restore`. There is no data migration between backends. The URL is a
  `PostgresUrl` whose `Debug`/`Display` go through `redact_url`, and the flag's parse error does not echo it.
  The store tests are written once (`store_tests!`): each runs on SQLite under `ops test`, and one `#[ignore]`d
  test runs the whole suite on a `postgres:17-alpine` container, a fresh database per case, under `ops qa`.
  TOTP (0008) and API tokens (0009), which landed on SQLite meanwhile, were ported the same way and run in the
  shared suite: `accept_totp_step` stays one conditional `UPDATE` (Postgres re-checks its `WHERE` after waiting on
  a racing update, so a code still logs in once), and `any_token_allows` reads the `scopes` arrays in Rust instead
  of SQLite's `json_each`. `valycheck admin disable-totp` opens the configured database, as `set-password` does.
- 2026-11-30: API tokens and a read-only JSON API landed (store migration 0009, `api_tokens`). A token is `vct_` plus
  64 hex digits (32 bytes from `getrandom`), shown once on the `/tokens` page and stored only as its SHA-256 (a
  `UNIQUE` lowercase-hex column the presented token is looked up by); a fast hash suits a high-entropy token, so no
  argon2 runs per request. `sha2` became a direct dependency of the web crate; it was already compiled through
  rust-embed and sqlx, so no new crate entered the tree. A token has a name, scopes (`read`, `metrics`; a
  `Scope` enum in the store, kept as a JSON array), its creation time and last use, updated on every request it
  authenticates. Revoking deletes the row. Tokens only ever authenticate as `Authorization: Bearer`; the admin's
  session does not open the API, and the API never accepts a session cookie, so it needs no CSRF defence. The API is
  `GET /api/v1/monitors`, `/api/v1/monitors/{id}` and `/api/v1/alerts` (the firing alerts), each needing `read`:
  monitors show id, name, kind, source, interval, labels, health (`null` before the first check), the last beat
  (time, up, down reason, latency in ms, certificate expiry) and 24h uptime from the minutely rollups; the check
  itself is never shown, since its URL may hold a password. Lists are wrapped (`{"monitors": [...]}`) so fields
  can be added; errors are `{"error": "..."}` with 401 (and `WWW-Authenticate: Bearer`) or 403
  (`insufficient_scope`). Responses are `no-store`. `/metrics` and `/metrics/monitors` accept either
  `VALYCHECK_METRICS_TOKEN` or a token with `metrics`, and are guarded as soon as either exists: creating the
  first metrics token closes them, revoking the last one (with no env token) opens them again.
- 2026-11-30: TOTP second factor landed (store migration 0008: `admin_totp`, `totp_recovery_codes`). Codes are the
  authenticator apps' default (RFC 6238, HMAC-SHA1, six digits, 30-second step), accepted for the current step or
  one either side. The key (160 random bits) is stored raw, since the app holds it too; `admin_totp.last_step` is
  the newest step a code was accepted for, advanced by one conditional `UPDATE` that also requires the key the code
  was checked against, so a code (even raced by two requests) logs in once and never against a replaced key.
  Enrolling while TOTP is on is refused (`INSERT ... DO NOTHING`), so racing enrolments cannot swap keys. Ten recovery codes of 80 random bits (`xxxx-xxxx-xxxx-xxxx`, base32) are shown once and
  stored as SHA-256 (no salt or argon2 needed at that entropy); a used one is deleted. Enrolment is on `/account`:
  the new key waits in the session, shown as an `otpauth://` URI, its base32 and a QR code, and is stored only once a
  code from it is right. The QR code is `qrcode` 0.15 with no default features (no image crate), drawn by a maud
  view as one SVG path; HMAC, SHA-1/SHA-256 and base32 come from `hmac`, `sha1`, `sha2` and `data-encoding`,
  already in the lock file through sqlx and hickory, so `qrcode` is the one new crate. A right password with TOTP
  on cycles the session id and marks it as awaiting a code for 5 minutes (`/login/code`, public), and does not
  clear the client's failure count: wrong codes count against the same per-client limiter as wrong passwords, so a
  known password buys no extra guesses. Turning TOTP off from `/account` takes a code or a recovery code (same
  limiter); `valycheck admin disable-totp` turns it off for a locked-out admin. `set-password` leaves TOTP as it is.
  Not done: regenerating recovery codes without turning TOTP off and on, and ending other sessions on enrolment.
- 2026-11-30: MQTT over TLS landed: an MQTT check's URL may be `mqtts://` (port 8883 by default), with `tls =
  "verify" | "insecure"` (the HTTP check's `TlsPolicy`, default verify) on `MqttCheck`; `check_rules` accepts
  `mqtt://` and `mqtts://`, and `tls` is ignored for plain `mqtt://` as it is for `ws://`. The leaf certificate's
  expiry is recorded on every beat that got through the handshake, down ones included (a refused `CONNECT`, a
  timeout waiting for the message), as the WebSocket check does; there is no `min_cert_days` (the expiry metric and
  alert rules cover it). The TLS plumbing the SMTP check had (one cached rustls config per policy on ring, the
  platform verifier, the any-certificate verifier for `insecure`, the expiry read) moved to `checks::tls` and is
  shared by SMTP and MQTT; the WebSocket check keeps its own copy for now, since it also sets ALPN `http/1.1`, and
  can move onto it later. No ALPN is sent for MQTT. No new crate. Tests run a fixture TLS broker with an rcgen
  certificate (verify refused, insecure up, expiry recorded, kept on a refusal), and the e2e kinds test has an
  `mqtts://` pair; the Mosquitto container test stays plain.
- 2026-11-30: Redis over TLS landed: a `rediss://` URL connects over TLS (same default port, 6379), with
  `tls = "verify" | "insecure"` (the HTTP check's `TlsPolicy`, verified when left out, ignored for `redis://`
  as WebSocket ignores it for `ws://`). The certificate's expiry is recorded once TLS is up, so a check that fails
  after the handshake (a wrong password, say) still reports it, as the WebSocket check does; there is no
  `min_cert_days` here, the expiry metric and alert rules cover it. The TLS plumbing the SMTP check had (one
  config per policy on ring, the platform verifier, the `insecure` verifier that still checks handshake
  signatures, the expiry of the leaf) moved to `crates/checks/src/tls.rs` and both checks use it; WebSocket keeps
  its own because it sets ALPN. No new crate. Tests run a TLS RESP fixture with an rcgen certificate (the test
  acceptor moved to `tls::tests` too); the e2e kinds test adds a TLS fixture. No TLS client certificates.
- 2026-11-30: the WebSocket check takes optional `headers` (`websocket = { url, headers = { Authorization = "Bearer ..." } }`),
  the HTTP check's shape (a name to value table; one `Name: value` per line in the form) and parsing: the checks
  crate's `header_map` builds both, so an invalid name or value is a down reason at run time that names the header
  but never quotes its value. They are added to tungstenite's upgrade request and replace what it already has, so
  `Host` and `Sec-WebSocket-Protocol` may be set; the headers the handshake owns (`Connection`, `Upgrade`,
  `Sec-WebSocket-Key`, `Sec-WebSocket-Version`) are refused by `check_rules`, compared without case. The
  check's `Debug` shows header names with `***` for every value; the form and the stored JSON hold the values, as
  they hold URL passwords. No new crate.

- 2026-12-01: releases are automated with forge (rsvalerio/forge@v1), as in ops and dbsec (TASK-0008.04). CI calls
  forge's `rust-ci` (`rust / verify`, `rust / qa`) plus a `deb` job. After CI passes on main, forge's `bump`
  runs cocogitto (`cog.toml`): a `feat` or `fix` since the last tag bumps the version, and the commit, `v<version>`
  tag and `CHANGELOG.md` are pushed signed as the my-cloud-ci App (owner `valycorp`), which then dispatches
  `release.yml` (cargo-dist 0.34, `dispatch-releases`, kept by hand through `allow-dirty = ["ci"]`). dist builds
  `x86_64` and `aarch64` linux-gnu tarballs on ubuntu-22.04 (glibc 2.35) and creates the GitHub release; two
  custom publish jobs follow, both skipped for prereleases:
  - `.deb`: a full service package, not forge's binary-only `publish-deb-dist`. `packaging/deb/build.sh` wraps
    dist's binary with a systemd unit (static `valycheck` system user so the CLI can run as it, `StateDirectory`
    `/var/lib/valycheck`, a strict sandbox, `CAP_NET_RAW` as the only capability, for ping), conffiles
    `/etc/valycheck/valycheck.env` and `valycheck.toml` (`root:valycheck 0640`, as it may hold secrets), and
    maintainer scripts. Installed means enabled but not started, as the first visit to `/setup` claims the admin;
    upgrades `try-restart`; purge deletes `/var/lib/valycheck` but keeps the user. forge's `apt-pool-push` puts
    both architectures in the `rsvalerio/apt` pool in one commit, keeping 3 versions. The CI `deb` job installs
    the package on the runner and checks the service end to end (modes, `/healthz`, a raw-socket ping, reload,
    reinstall, purge).
  - GHCR: `ghcr.io/valycorp/valycheck:<version>` and `:latest`, the Dockerfile built on native amd64 and arm64
    runners and joined into one manifest.
- 2026-12-03: forge v0.9.0 and ops 0.98.2. The `.deb`'s fields (description, unit, conffiles, user, state dir) move
  to `packaging/deb/package.yml`, which `publish-deb-dist.yml` and the CI `deb` job both pass as deb-from-dist's
  `spec`, so CI tests the package the release ships. The CI job packages its `cargo build --profile dist` binary
  directly (`binary:`) instead of faking a dist tarball. ops 0.98.2 names the wrapper `publish-deb-dist`, as
  forge's `release.yml` does, so `.ops.toml` drops the two waivers that covered the difference.
- 2026-12-02: valycheck moves onto forge v0.8.0, which absorbed what it carried itself. The `.deb` is now forge's
  `publish-deb-dist` in service mode (`systemd-units`, `conffiles`, `system-user`, `state-dir`), which generates
  the control file and maintainer scripts `packaging/deb/build.sh` used to write; `packaging/deb` keeps only the unit
  and the two `/etc` files, and libc6 in Depends is read from the binary. The CI `deb` job builds it with forge's
  `deb-from-dist` and checks it with `deb-service-smoke`. `publish-ghcr.yml` wraps forge's `publish-ghcr`, and
  `release.yml` is forge's canonical template. Bump needs neither `owner` nor an `env RUSTC_WRAPPER=` hook.
- 2026-12-01: hardening of web auth (code-review wave 9). New setting `VALYCHECK_TRUSTED_PROXIES`
  (`--trusted-proxy`, comma-separated IPs, default none): a request from one of them counts against the rightmost
  untrusted `X-Forwarded-For` address in login rate limiting; without it the peer address is used, so behind a proxy
  every visitor shares one limit. `VALYCHECK_BASE_URL` is now parsed at startup (an absolute `http(s)` URL with a
  host, no query or fragment) and refused otherwise. The limiter counts an attempt before verifying it (reserve, then
  clear or keep), at most two argon2 jobs run at once process-wide, and every response carries a
  `default-src 'self'; frame-ancestors 'none'` policy, `nosniff` and `Referrer-Policy: same-origin` (a handler's own
  policy, the badge's, wins). The request trace span records the matched route, never the raw path.
- 2026-12-02: public status pages stay unframeable (TASK-0164). Every response, `/status/<slug>` included, keeps
  `frame-ancestors 'none'`; there is no exception for `/status/*`, per page, or by setting. A site that wants to
  show a status page links to it, or shows the monitor's SVG badge as an image. One policy for every page leaves no
  per-route exception to keep correct beside the admin pages, which must never be framed, and embedding status pages
  was never a stated need.
- 2026-12-05: the UI is styled with Basecoat CSS and has a light and a dark theme. The pages load the prebuilt
  `basecoat.cdn.min.css` (the default style, vega), vendored like htmx and checked the same way, then `app.css`,
  which holds valycheck's theme and layout; nothing of Basecoat's is edited and no other style is stacked on it.
  There is still no Node toolchain and no build step. The components used are the CSS-only ones (buttons, badges,
  cards, tables, fields, alerts); tabs stay links and confirmations stay `hx-confirm`. Basecoat's JavaScript is not
  vendored: with no component that needs it, the only thing left to use it for is the theme switch, so `theme.js`
  (some thirty lines, ours) applies the saved choice or the system's before the page paints and switches it. It keeps
  the choice where Basecoat's own switcher keeps it (`themeMode`) and darkens the same way (the `dark` class on
  `<html>`), so the public status pages darken too and the runtime can be vendored later without a change. The policy
  gains `img-src 'self' data:`: Basecoat's stylesheet carries its select chevrons as `data:` images.
- 2026-12-05: the interface has a design of its own, on top of Basecoat (the same day it moved onto it). It is an instrument:
  B612 is the face, self-hosted in two files (drawn for aircraft panels, its digits all one width), set at 15px; colour means
  state and everything else is ink, a navy on cool paper by day and pale on a navy night after; only "down" is a solid block,
  the other states are tinted lamps with a dot, so a healthy page stays quiet. `app.css` re-values Basecoat's own colour
  variables, so every component follows without a rule per component. The 24-hour strip is one band (5px bars, a 1px gap,
  28px tall) and a sparkline is 40px. The font is vendored like the others (three copies checked, hash pinned), and the
  stylesheet names each font file's content hash itself, since a stylesheet cannot call `assets::url`; a test keeps the two
  in step. Barlow and IBM Plex Sans were tried on real pages first, and set aside.
- 2026-12-02: lettre's copy of the SMTP password is accepted (TASK-0177). `Secret` zeroizes on drop, but `Mailer`
  hands lettre a plain `String` in `Credentials`, which the transport keeps for the Mailer's life and frees unwiped.
  Building the transport per send would not help: lettre formats the password into new, unzeroized strings for every
  AUTH exchange (`Mechanism::response`, then base64), so each send would leave copies behind, and more of them.
  Wiping them needs lettre to zeroize `Credentials` and its AUTH buffers upstream; until then the copy stays.
- 2026-12-02: JSON pointer assertions stored before pointers were validated (`status`, `/a~b`) are rewritten in
  the database when the store opens (TASK-0178): `Store::connect` and `Store::open` repair each such `check_json`
  with `JsonPointer::from_legacy`, write it back, and log at info how many monitors they rewrote. Loading a monitor
  is strict again: a `check_json` that does not parse is `Corrupt`, and so is a legacy row the repair cannot fix,
  which is left as it is.
- 2026-12-06: sends no longer run one at a time in the dispatcher's task (code-review wave 33; it replaces that
  sentence of the 2026-11-29 alert-dispatch decision). Up to 16 run at once, each in its own task and never two to
  one receiver, so a receiver still sees its groups in order, and the dispatcher keeps handling transitions, resolves
  and route changes while they run. A send's outcome comes back to the dispatcher as a report, which logs it and
  closes its flush; alerts resolved while a send ran stay in the group for the next flush, and a notifier that
  panics is logged as a failed send. Cancelling abandons every send in flight unlogged, as before. Why: one
  unreachable receiver (33s a send by default) held back every other receiver's notifications and, once 256 inputs
  were queued, every transition and resolve behind it, during an incident.
- 2026-12-06: a group is identified by what its route matches and where it sends, not by the route's position
  (code-review wave 33; it replaces the key format of the 2026-11-29 alert-dispatch decision). The key is
  `<chain>><receiver>:{label="value",...}`, where the chain is the matchers of each ancestor, from the root, and
  the route's own, sorted and joined with `/`: `team="core">pager:{...}`, or `>pager:{...}` for a route with no
  matchers above it. Why: a route's position moved whenever one was inserted above it or siblings were reordered,
  which dropped the notification log of every group after it and re-sent every firing alert, on a reload and again
  on a restart. Now a route keeps its groups' logs through such edits and loses them when its matchers or its
  receiver change. A webhook body's `groupKey` and the group the web UI shows a send under follow the key, so they
  read differently once, after the upgrade. `Route::path` stays what names a route in errors. Stored `notifications` rows are not rewritten:
  on start the dispatcher reads a key of the old form `<position>:{...}` as the key of the route now at that
  position when it still sends to the row's receiver, and drops it otherwise, so that group is notified again like
  any group without a log.
- 2026-12-15: "Sign in with Google" for the single admin, hand-rolled on crates already in the tree (reqwest,
  sha2, getrandom, data-encoding); no OAuth or OIDC crate. Off unless `VALYCHECK_GOOGLE_CLIENT_ID`,
  `VALYCHECK_GOOGLE_CLIENT_SECRET`, `VALYCHECK_GOOGLE_ALLOWED_EMAILS` and `VALYCHECK_BASE_URL` are set. Why: the
  crates measured (`openidconnect`/`axum-oidc` pull `rsa` with RUSTSEC-2023-0071; `openid` forces
  `serde_json/preserve_order`; `oauth2` 5 needs reqwest 0.12) cost more than the flow. The ID token is read
  without a signature check, as it comes straight from Google's token endpoint over TLS for the client secret
  (OIDC Core 3.1.3.7, item 6); iss, aud, exp, nonce and a verified email on the allowlist are checked, and PKCE
  and `state` bind the callback to the browser in a `SameSite=Lax` flow cookie, since the `Strict` session cookie
  is not sent on the way back. The callback answers a page that moves on to `/` itself, so the session cookie it
  sets is sent. The admin is still created on `/setup` with a password first, and TOTP, when on, is still asked
  for after Google. The login page links to the start on `VALYCHECK_BASE_URL`, so the flow cookie is set on the host
  Google returns to. Token requests are limited per client like passwords, in a window of their own, so failures at
  Google never lock the password out.

## Handoff: next session

State on 2026-12-01: phases 0-6 are done. From phase 7, TOTP (TASK-0057), API tokens with the read-only JSON API
(TASK-0058) and the optional Postgres store (TASK-0056) are done, as are TLS for MQTT and Redis and WebSocket headers
(TASK-0059..0061). The review owed on those PRs is done (#53), with its follow-ups (TASK-0008.01..03). The release
pipeline (TASK-0008.04) is in place; see the 2026-12-01 decision. `ops backlog` gives the overview of `.backlog/`.

Open work:

- **Parked**: chat receivers (TASK-0054), until asked for.
- **First release**: the first bump after the pipeline lands has no earlier tag to start from, so cog should make it
  v0.1.0 (the version Cargo.toml already has). Then: make the ghcr.io package public (a new package is private), and
  check `apt install valycheck` from rsvalerio/apt on a clean Debian.
