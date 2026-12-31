# valycheck

valycheck is a self-hosted uptime monitor: one Rust binary and one SQLite file
(or, optionally, a Postgres database).
The web UI is server-rendered HTML (maud) with htmx for forms and partial updates
and Server-Sent Events for live status, styled with [Basecoat](https://basecoatui.com)
in a light and a dark theme, and set in [B612](https://github.com/polarsys/b612). The only JavaScript is the vendored htmx file and a
small theme script.

## Status

Usable. Phases 0 to 6 of the [plan](plans/PLAN.md) are done,
and from phase 7 so are TOTP, API tokens with a read-only JSON API, and the
optional Postgres store. Chat receivers are parked until asked for. Releases
(Linux binaries, a Debian package and a container image) are cut automatically
from conventional commits; see [Installing](#installing) and
[Releasing](#releasing). The work is tracked in `.backlog/`.

## Features

- Checks: HTTP (status, body, JSON pointer, response-time and TLS-expiry assertions;
  redirects followed only on the URL's own host unless `follow_redirects = "any_host"`),
  TCP, DNS, ping, push, Docker containers, PostgreSQL, MySQL, Redis, MQTT,
  WebSocket, SMTP (with STARTTLS and certificate expiry) and SNMP v2c.
- Monitors as code in `valycheck.toml`, alongside monitors created in the UI.
- A dashboard with live status, beats, uptime bars and response-time sparklines;
  monitors filtered and grouped by label.
- Alerting on Alertmanager's model: label-matching routes pick receivers (email,
  webhook, an external Alertmanager), with grouping, repeat intervals and templates.
- Maintenance windows that mute the alerts they cover.
- Public status pages and SVG badges.
- Prometheus endpoints: `/metrics` for valycheck itself and `/metrics/monitors`
  for what it monitors.
- SQLite storage by default, or Postgres (see [Postgres](#postgres)).
- A read-only JSON API (`/api/v1/`) behind scoped API tokens made in the UI.
- Backups with SQLite's `VACUUM INTO`, on demand or scheduled, and a Docker image.

## Installing

### Debian and Ubuntu (amd64, arm64)

The package installs valycheck as a systemd service run by a `valycheck` system
user, with its settings in `/etc/valycheck` and its data in `/var/lib/valycheck`:

```sh
sudo apt update && sudo apt install -y curl gpg
sudo install -d -m 0755 /etc/apt/keyrings
curl -fsSL https://rsvalerio.github.io/apt/public.key \
  | sudo gpg --dearmor -o /etc/apt/keyrings/rsvalerio.gpg
echo "deb [arch=$(dpkg --print-architecture) signed-by=/etc/apt/keyrings/rsvalerio.gpg] https://rsvalerio.github.io/apt stable main" \
  | sudo tee /etc/apt/sources.list.d/rsvalerio.list
sudo apt update && sudo apt install valycheck
```

The service is enabled but not started, as whoever reaches `/setup` first creates
the admin. Review `/etc/valycheck/valycheck.env` (it listens on `127.0.0.1:3001`
and expects HTTPS from a reverse proxy), create the admin, then start it:

```sh
sudo systemd-run --pty --wait --collect -p User=valycheck \
  -p EnvironmentFile=/etc/valycheck/valycheck.env \
  valycheck admin set-password --username admin
sudo systemctl start valycheck
```

Monitors as code go in `/etc/valycheck/valycheck.toml`, which
`sudo systemctl reload valycheck` applies; the full example is in
`/usr/share/doc/valycheck/`. Both files are dpkg conffiles, so upgrades keep your
edits. `apt purge valycheck` deletes `/var/lib/valycheck` too. The unit grants
`CAP_NET_RAW` for ping checks; Docker checks need the socket's group
(`sudo systemctl edit valycheck`, then `[Service]` `SupplementaryGroups=docker`).

### Container image

`ghcr.io/valycorp/valycheck` (amd64 and arm64), tagged with each version and
`latest`. See [Running with Docker](#running-with-docker).

### Binaries

Each [GitHub release](https://github.com/valycorp/valycheck/releases) has
`valycheck-<arch>-unknown-linux-gnu.tar.gz` for `x86_64` and `aarch64`, with
SHA-256 sums, and a shell installer.

## Configuration

Every flag can also be set through a `VALYCHECK_*` environment variable:

| Variable | Meaning |
|---|---|
| `VALYCHECK_DATA_DIR` | Directory holding the SQLite file |
| `VALYCHECK_DATABASE_URL` | Keep the store in Postgres (`postgres://...`) instead of the SQLite file (default: unset, SQLite) |
| `VALYCHECK_LISTEN` | Listen address (default `127.0.0.1:3001`) |
| `VALYCHECK_LOG` | tracing filter |
| `VALYCHECK_BASE_URL` | Public URL (an absolute `http(s)://` URL), used for links in notifications, push URLs and form posts behind a proxy |
| `VALYCHECK_TRUSTED_PROXIES` | Comma-separated reverse-proxy IP addresses whose `X-Forwarded-For` names the client for login rate limiting (default: none). Behind a proxy without it, every visitor shares the proxy's limit of 5 failed logins per 15 minutes, so anyone can lock the admin out |
| `VALYCHECK_CONFIG` | Path to `valycheck.toml` |
| `VALYCHECK_RETENTION` | How long raw beats are kept (default `30d`) |
| `VALYCHECK_SECURE_COOKIE` | Mark the session cookie `Secure` (default `true`; `false` for plain HTTP) |
| `VALYCHECK_METRICS_TOKEN` | Bearer token `/metrics` and `/metrics/monitors` require (default: open; see [API tokens](#api-tokens)) |
| `VALYCHECK_GOOGLE_CLIENT_ID` | Turns on "Sign in with Google" with this OAuth web client (default: off; needs `VALYCHECK_BASE_URL`, and the client's redirect URI `<base url>/login/google/callback`) |
| `VALYCHECK_GOOGLE_CLIENT_SECRET` | That client's secret |
| `VALYCHECK_GOOGLE_ALLOWED_EMAILS` | The Google accounts (comma-separated emails) that sign in as the admin |
| `VALYCHECK_BACKUP_INTERVAL` | Back up into `<data dir>/backups` this often, such as `1d` (default: off) |
| `VALYCHECK_BACKUP_KEEP` | How many scheduled backups to keep (default `7`) |

`examples/valycheck.toml` shows every check kind, receivers and routes;
`valycheck --check-config --config examples/valycheck.toml` validates a file and
prints the effective settings. The admin account is created on the `/setup` page at
first start, or with `valycheck admin set-password --username <name>`, which reads the
password from standard input and also resets a lost one (ending every session).
The admin can turn on a TOTP second factor on the Account page; an admin locked out
of the authenticator app turns it off again with `valycheck admin disable-totp`.

"Sign in with Google" signs in as that same admin, and TOTP is still asked for when it
is on. Allow only Gmail or Google Workspace addresses: for any other address Google
checked who owns the mailbox only when the Google account was made, so a former owner can
still sign in. Taking an email off `VALYCHECK_GOOGLE_ALLOWED_EMAILS` stops new sign-ins
but ends no open session; `valycheck admin set-password` ends them all.

## API tokens

The **API tokens** page makes tokens for scripts: each has a name and scopes, is
shown once, and is stored only as its SHA-256. Send one as
`Authorization: Bearer <token>`.

- `read` opens the JSON API: `GET /api/v1/monitors`, `GET /api/v1/monitors/<id>`
  (health, labels, kind, last beat, 24h uptime; never the check's URL) and
  `GET /api/v1/alerts` (the firing alerts).
- `metrics` opens `/metrics` and `/metrics/monitors`. Once a token with this scope
  exists (or `VALYCHECK_METRICS_TOKEN` is set), those endpoints need a token.

```sh
curl -H "Authorization: Bearer $VALYCHECK_TOKEN" http://127.0.0.1:3001/api/v1/monitors
```

## Backups

With the default SQLite store (for Postgres, see [Postgres](#postgres)), all of
valycheck's state is one SQLite file, `<data dir>/valycheck.db`. Back it up
while valycheck runs (the copy is consistent, made with SQLite's `VACUUM INTO`):

```sh
valycheck backup /backups/valycheck-$(date -u +%Y%m%d).db   # refuses an existing file
```

The copy is written beside the target as a `.partial` file and hard-linked into
place, so the backup directory must be on a file system with hard links (not FAT
or exFAT); a file that appears at the target meanwhile is never overwritten.

With `VALYCHECK_BACKUP_INTERVAL` set, valycheck also backs up on its own into
`<data dir>/backups` as `valycheck-<UTC time>.db` and keeps only the newest
`VALYCHECK_BACKUP_KEEP`. Copy them off the machine: a backup on the same disk does
not survive the disk.

To restore, stop valycheck, replace the database with the backup and delete the old
write-ahead log beside it, then start valycheck again:

```sh
cp /backups/valycheck-20261129.db data/valycheck.db
rm -f data/valycheck.db-wal data/valycheck.db-shm
```

## Postgres

SQLite is the default and needs nothing set up. To keep the store in Postgres
instead, create an empty database owned by a role valycheck logs in as, and point
`VALYCHECK_DATABASE_URL` at it:

```sh
createuser valycheck --pwprompt
createdb valycheck --owner valycheck
VALYCHECK_DATABASE_URL='postgres://valycheck:<password>@db.example.com/valycheck?sslmode=verify-full' \
  valycheck
```

valycheck creates its tables on start (and a `tower_sessions` schema for the login
sessions), so the role needs to own the database or have `CREATE` on it. The URL
takes the usual libpq options (`sslmode`, `sslrootcert`, `application_name`,
...); what it leaves out comes from the `PG*` environment variables. TLS is
verified against the system's root certificates. Without an `sslmode` in the URL
or a valid `PGSSLMODE`, a server on another host is reached with
`sslmode=verify-full` (one on `localhost`, a loopback address or a Unix socket
keeps libpq's `prefer`); where a `hostaddr` (URL or `PGHOSTADDR`) is set, that
address decides it. A `PGSSLMODE` that is not a mode is ignored with a warning.
The mode in use is logged at startup. Each statement is cancelled after 2 minutes
and each lock wait after 5 seconds, unless the URL's `options` set
`statement_timeout` or `lock_timeout`; and a call that gets no answer at all
from the server, as over a dropped route, fails after 3 minutes and its
connection is closed. The URL is never logged or
printed in full: the password shows as `***`.

There is no migration of data between the two backends: switching starts with an
empty store (monitors from `valycheck.toml` come back on their own).

`valycheck backup` and `VALYCHECK_BACKUP_INTERVAL` copy the SQLite file only and are
refused with Postgres. Back Postgres up with its own tools instead, for example:

```sh
pg_dump --format=custom --file=valycheck-$(date -u +%Y%m%d).dump \
  'postgres://valycheck:<password>@db.example.com/valycheck'
# restore into an empty database (stop valycheck first):
pg_restore --dbname='postgres://valycheck:<password>@db.example.com/valycheck' \
  valycheck-20261129.dump
```

## Ping checks

Ping checks send ICMP echo requests. valycheck first opens an unprivileged ICMP
datagram socket, which Linux allows when the process's group is in
`net.ipv4.ping_group_range` (many distributions set `0 2147483647`, everyone), and
falls back to a raw socket, which needs `CAP_NET_RAW`. When neither is allowed the
check is down with a message saying so. To allow one (for the Docker image, see
[Running with Docker](#running-with-docker)):

```sh
sudo sysctl -w net.ipv4.ping_group_range="0 2147483647"   # unprivileged ping
sudo setcap cap_net_raw+ep "$(command -v valycheck)"      # or: raw sockets
```

## Running with Docker

The image runs the release binary on Debian slim as a non-root user (uid 10001).
Its SQLite file lives in the `/data` volume (`VALYCHECK_DATA_DIR=/data`) and it
listens on `0.0.0.0:3001`:

```sh
docker run -d --name valycheck -p 3001:3001 -v valycheck-data:/data \
  -e VALYCHECK_SECURE_COOKIE=false \
  ghcr.io/valycorp/valycheck:latest
```

`docker build -t valycheck .` builds the same image from a checkout.

`VALYCHECK_SECURE_COOKIE=false` is for plain HTTP; leave it out behind an HTTPS reverse
proxy. To use a `valycheck.toml`, mount it and point `VALYCHECK_CONFIG` at it
(`-v ./valycheck.toml:/etc/valycheck.toml:ro -e VALYCHECK_CONFIG=/etc/valycheck.toml`).
A bind-mounted data directory must be writable by uid 10001.

The image's `HEALTHCHECK` asks `/healthz` on port 3001 (with bash's `/dev/tcp`, as the
image has no curl). If you change `VALYCHECK_LISTEN`'s port, override it with
`--health-cmd` or turn it off with `--no-healthcheck`. Kubernetes ignores it: use an
`httpGet` probe on `/healthz`.

**Ping checks** need unprivileged ICMP sockets, as the process runs as a non-root user
and so cannot use `CAP_NET_RAW` (Docker grants capabilities to root only). Docker
20.10 and later, and Podman, already set `net.ipv4.ping_group_range` to
`0 2147483647` inside each container. Elsewhere, set it per container:

```sh
docker run --sysctl net.ipv4.ping_group_range="0 2147483647" ...
```

In Kubernetes it is a safe sysctl, set in the pod's `securityContext.sysctls`.

**Docker checks** read the Docker Engine API. Mount the socket and give uid 10001 its
group, which owns it on the host (`stat -c %g /var/run/docker.sock`):

```sh
docker run -v /var/run/docker.sock:/var/run/docker.sock:ro --group-add "$(stat -c %g /var/run/docker.sock)" ...
```

Access to that socket is root on the host in all but name, so prefer a read-only
socket proxy (one that allows only `GET /containers`) and `host = "tcp://proxy:2375"`.

## Development

The toolchain and gate tools are pinned in `mise.toml`:

```sh
mise trust && mise install
ops verify          # fast gate: fmt, clippy, build, doc and file checks
ops qa              # full gate: dependencies, tests, security scan
ops backlog         # the task overview
```

Use `ops`, not raw cargo. See [AGENTS.md](AGENTS.md) for the crate layout and workflow.

### Releasing

Releases follow the conventional commits on `main`; nobody tags by hand. After CI
passes on `main`, the Bump workflow (forge's `bump.yml`, which runs `ops bump` with
`[bump]` in `.ops.toml`) bumps the version when there is a `feat`, a `fix` or a
breaking change since the last tag, pushes the commit, the `v<version>` tag and
`CHANGELOG.md` as the my-cloud-ci GitHub App, and dispatches the Release workflow. That one (cargo-dist, `dist-workspace.toml`)
builds the Linux binaries, creates the GitHub release, then publishes the .debs to
the `rsvalerio/apt` pool (`publish-deb-dist.yml`, around forge's publish-deb-dist;
its fields in `packaging/deb/package.yml`, shared with the CI `deb` job; the unit
and `/etc` files beside it) and the image to ghcr.io
(`publish-ghcr.yml`, around forge's publish-ghcr). Prereleases get neither.
`release.yml` is a copy of forge's canonical template; forge's docs/consuming.md
("release.yml for cargo-dist") says how it follows a dist upgrade.

## Licence

Apache-2.0. See [LICENSE](LICENSE).

## Credits

valycheck takes its inspiration from [Uptime Kuma](https://github.com/louislam/uptime-kuma)
for which features are worth having, and from
[Prometheus Alertmanager](https://github.com/prometheus/alertmanager) for its alerting
model. No code is copied from either, and valycheck is not compatible with Uptime Kuma's
database, API or configuration.
