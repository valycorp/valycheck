//! Runtime settings (flags and `VALYCHECK_*` variables) and `valycheck.toml`.
//!
//! [`Settings`] is parsed once by clap: a flag wins over its environment
//! variable, which wins over the default. [`FileConfig`] is `valycheck.toml`,
//! parsed into the core types and validated as a whole by [`FileConfig::load`].
//! On SIGHUP the caller runs [`reload`], which swaps the config only when the
//! new file is valid and returns the [`Diff`] for the scheduler to apply.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::{self, Write as _},
    io,
    net::{IpAddr, SocketAddr},
    num::NonZero,
    path::{Path, PathBuf},
    str::FromStr,
    sync::Arc,
    time::Duration,
};

use clap::{Parser, Subcommand, builder::BoolishValueParser};
use jiff::{Span, SpanRelativeTo};
use serde::Deserialize;
use tracing_subscriber::{EnvFilter, filter::ParseError};
use valycheck_core::{Monitor, MonitorId, Source};
use valycheck_notify::{Alerting, NamedReceiver, Receiver, RouteDef, Smtp, Window, Windows};
use valycheck_store::{Database, PostgresUrl};
use valycheck_web::{BaseUrl, StatusPage};
use zeroize::Zeroizing;

/// The SQLite database file, inside the data directory.
pub const DB_FILE: &str = "valycheck.db";

/// What valycheck runs with: every flag also reads a `VALYCHECK_*` variable.
#[derive(Debug, Parser)]
#[command(version, about)]
pub struct Settings {
    /// Directory holding the SQLite database file (and scheduled backups).
    #[arg(long, env = "VALYCHECK_DATA_DIR", default_value = "data")]
    pub data_dir: PathBuf,
    /// A Postgres URL (`postgres://user:password@host/db`) to keep the
    /// store in instead of the SQLite file in the data directory.
    #[arg(
        long,
        env = "VALYCHECK_DATABASE_URL",
        hide_env_values = true,
        value_parser = PostgresUrlParser,
    )]
    pub database_url: Option<PostgresUrl>,
    /// Address the web server listens on.
    #[arg(long, env = "VALYCHECK_LISTEN", default_value = "127.0.0.1:3001")]
    pub listen: SocketAddr,
    /// Log filter, such as `info` or `valycheck=debug,warn`.
    #[arg(long, env = "VALYCHECK_LOG", default_value = "info")]
    pub log: LogFilter,
    /// The public URL valycheck is reached at, for links in notifications,
    /// push URLs and form posts behind a proxy: an absolute `http` or
    /// `https` URL, such as `https://status.example.com`.
    #[arg(long, env = "VALYCHECK_BASE_URL")]
    pub base_url: Option<BaseUrl>,
    /// Reverse proxies (IP addresses, comma-separated) whose
    /// `X-Forwarded-For` names the client that login rate limiting counts
    /// against; without any, every client counts as its peer address.
    #[arg(long = "trusted-proxy", env = "VALYCHECK_TRUSTED_PROXIES", value_delimiter = ',')]
    pub trusted_proxies: Vec<IpAddr>,
    /// Path to `valycheck.toml`; without one, no monitors come from a file.
    #[arg(long, env = "VALYCHECK_CONFIG")]
    pub config: Option<PathBuf>,
    /// How long raw beats are kept, such as `30d` or `720h`.
    #[arg(long, env = "VALYCHECK_RETENTION", default_value = "30d")]
    pub retention: Retention,
    /// Mark the session cookie `Secure`, so browsers send it over HTTPS
    /// only; `false` to serve plain HTTP on a trusted network.
    #[arg(
        long,
        env = "VALYCHECK_SECURE_COOKIE",
        default_value_t = true,
        action = clap::ArgAction::Set,
        value_parser = BoolishValueParser::new(),
    )]
    pub secure_cookie: bool,
    /// A bearer token `/metrics` and `/metrics/monitors` require; open
    /// without one.
    #[arg(
        long,
        env = "VALYCHECK_METRICS_TOKEN",
        hide_env_values = true,
        value_parser = SecretParser,
    )]
    pub metrics_token: Option<Secret>,
    /// Scheduled backups.
    #[command(flatten)]
    pub backup: BackupSettings,
    /// Validate the configuration, print it and exit.
    #[arg(long)]
    pub check_config: bool,
    /// A task to run instead of the monitor.
    #[command(subcommand)]
    pub command: Option<Command>,
}

/// The subcommands; without one, valycheck runs the monitor.
#[derive(Debug, Clone, PartialEq, Eq, Subcommand)]
pub enum Command {
    /// Manage the admin account.
    Admin {
        /// What to do.
        #[command(subcommand)]
        action: AdminCommand,
    },
    /// Write a consistent copy of the database to `path`, which must not
    /// exist yet; safe while valycheck runs.
    Backup {
        /// The backup file to create.
        path: PathBuf,
    },
}

/// `valycheck admin ...`.
#[derive(Debug, Clone, PartialEq, Eq, Subcommand)]
pub enum AdminCommand {
    /// Set the admin's password, read as one line from standard input, and
    /// end every login session.
    SetPassword {
        /// The admin's username: needed when there is no admin yet, and
        /// renames the admin otherwise.
        #[arg(long)]
        username: Option<String>,
    },
    /// Turn the admin's TOTP second factor off and delete its recovery
    /// codes, for an admin locked out of the authenticator app.
    DisableTotp,
}

/// A value kept out of logs and debug output, such as a token.
///
/// The text is zeroed when the last handle to it drops. clap requires every
/// value it parses to be `Clone`, so a `Secret` is, but a clone shares the one
/// zeroed buffer rather than copying the text.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(Arc<Zeroizing<String>>);

impl Secret {
    /// The secret itself.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl FromStr for Secret {
    type Err = &'static str;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        if s.trim().is_empty() {
            return Err("must not be empty");
        }
        if s.chars().any(char::is_whitespace) {
            return Err("must not contain whitespace");
        }
        Ok(Self(Arc::new(Zeroizing::new(s.to_owned()))))
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret([redacted])")
    }
}

/// Parses a [`Secret`] without repeating it in the error, as clap's own
/// message would: a rejected token is, but for a stray space, the real one.
#[derive(Debug, Clone, Copy)]
struct SecretParser;

impl clap::builder::TypedValueParser for SecretParser {
    type Value = Secret;

    fn parse_ref(
        &self,
        cmd: &clap::Command,
        arg: Option<&clap::Arg>,
        value: &std::ffi::OsStr,
    ) -> Result<Secret, clap::Error> {
        let name = arg.map_or_else(|| "the secret".to_owned(), ToString::to_string);
        let why = match value.to_str().map(str::parse::<Secret>) {
            Some(Ok(secret)) => return Ok(secret),
            Some(Err(why)) => why,
            None => "is not UTF-8",
        };
        let message = format!("invalid value for {name}: {why}\n");
        Err(clap::Error::raw(clap::error::ErrorKind::ValueValidation, message).with_cmd(cmd))
    }
}

/// Parses `--database-url` without repeating it in the error, as clap's
/// own message would: the URL may hold a password.
#[derive(Debug, Clone, Copy)]
struct PostgresUrlParser;

impl clap::builder::TypedValueParser for PostgresUrlParser {
    type Value = PostgresUrl;

    fn parse_ref(
        &self,
        cmd: &clap::Command,
        arg: Option<&clap::Arg>,
        value: &std::ffi::OsStr,
    ) -> Result<PostgresUrl, clap::Error> {
        let name = arg.map_or_else(|| "--database-url".to_owned(), ToString::to_string);
        let why = match value.to_str().map(str::parse::<PostgresUrl>) {
            Some(Ok(url)) => return Ok(url),
            Some(Err(e)) => with_causes(&e),
            None => "is not UTF-8".to_owned(),
        };
        let message = format!("invalid value for {name}: {why}\n");
        Err(clap::Error::raw(clap::error::ErrorKind::ValueValidation, message).with_cmd(cmd))
    }
}

/// `e` followed by each of its sources, `: `-separated.
fn with_causes(e: &dyn std::error::Error) -> String {
    let mut text = e.to_string();
    let mut source = e.source();
    while let Some(cause) = source {
        text.push_str(": ");
        text.push_str(&cause.to_string());
        source = cause.source();
    }
    text
}

impl Settings {
    /// The database the store lives in: Postgres when a URL is set, else
    /// the SQLite file in the data directory.
    pub fn database(&self) -> Database {
        self.database_url
            .clone()
            .map_or_else(|| Database::Sqlite(self.data_dir.join(DB_FILE)), Database::Postgres)
    }

    /// Loads the file named by [`Settings::config`], or an empty config when
    /// none is named.
    pub fn load_file(&self) -> Result<FileConfig, ConfigError> {
        self.config.as_deref().map_or_else(|| Ok(FileConfig::default()), FileConfig::load)
    }

    /// The effective settings and file monitors, one `key = value` per line.
    pub fn summary(&self, file: &FileConfig) -> String {
        let none = || "(none)".to_owned();
        let names: Vec<&str> = file.monitors.iter().map(Monitor::name).collect();
        let receivers: Vec<&str> = file.alerting.receivers().keys().map(String::as_str).collect();
        let slugs: Vec<&str> = file.status_pages.iter().map(|p| p.slug.as_str()).collect();
        let windows: Vec<&str> = file.maintenance.iter().map(Window::name).collect();
        let proxies: Vec<String> = self.trusted_proxies.iter().map(ToString::to_string).collect();
        let mut out = String::new();
        for (key, value) in [
            ("data_dir", self.data_dir.display().to_string()),
            ("database", self.database().to_string()),
            ("listen", self.listen.to_string()),
            ("log", self.log.to_string()),
            ("base_url", self.base_url.as_ref().map_or_else(none, ToString::to_string)),
            ("trusted_proxies", proxies.join(", ")),
            ("config", self.config.as_ref().map_or_else(none, |p| p.display().to_string())),
            ("retention", self.retention.to_string()),
            ("secure_cookie", self.secure_cookie.to_string()),
            (
                "metrics_token",
                self.metrics_token.as_ref().map_or_else(none, |_| "(set)".to_owned()),
            ),
            (
                "backup_interval",
                self.backup.backup_interval.as_ref().map_or_else(none, ToString::to_string),
            ),
            ("backup_keep", self.backup.backup_keep.to_string()),
            ("monitors", names.join(", ")),
            ("receivers", receivers.join(", ")),
            ("smtp", file.smtp.as_ref().map_or_else(none, |s| format!("{}:{}", s.host, s.port))),
            ("routes", file.alerting.routes().routes().len().to_string()),
            ("status_pages", slugs.join(", ")),
            ("maintenance", windows.join(", ")),
        ] {
            let _ = writeln!(out, "{key} = {value}");
        }
        out
    }
}

/// A log filter, such as `info` or `valycheck=debug,warn`, checked when
/// parsed so an invalid one fails argument parsing and `--check-config`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogFilter(String);

impl LogFilter {
    /// The filter for the log subscriber.
    pub fn env_filter(&self) -> EnvFilter {
        // Checked by `from_str`, so no directive is dropped here.
        EnvFilter::new(&self.0)
    }
}

impl FromStr for LogFilter {
    type Err = ParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        EnvFilter::try_new(s)?;
        Ok(Self(s.to_owned()))
    }
}

impl fmt::Display for LogFilter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// How long raw beats are kept: a positive duration where a day is 24 hours.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Retention {
    duration: Duration,
    text: String,
}

impl Retention {
    /// The length of time as a [`Duration`].
    pub const fn as_duration(&self) -> Duration {
        self.duration
    }
}

impl FromStr for Retention {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let expected = "expected a positive duration such as \"30d\" or \"720h\"";
        let span: Span = s.parse().map_err(|e| format!("{expected} ({e})"))?;
        let signed = span
            .to_duration(SpanRelativeTo::days_are_24_hours())
            .map_err(|e| format!("{expected} ({e})"))?;
        if !signed.is_positive() {
            return Err(format!("{expected}; it must be greater than zero"));
        }
        let duration = Duration::try_from(signed).map_err(|e| e.to_string())?;
        Ok(Self { duration, text: s.to_owned() })
    }
}

impl fmt::Display for Retention {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

/// The scheduled backups' settings.
#[derive(Debug, Clone, PartialEq, Eq, clap::Args)]
pub struct BackupSettings {
    /// How often to back up into `<data_dir>/backups`, such as `1d` or
    /// `6h` (at least `1m`); no scheduled backups without it.
    #[arg(long, env = "VALYCHECK_BACKUP_INTERVAL")]
    pub backup_interval: Option<Every>,
    /// How many scheduled backups to keep; older ones are deleted.
    #[arg(long, env = "VALYCHECK_BACKUP_KEEP", default_value = "7")]
    pub backup_keep: NonZero<usize>,
}

/// How often scheduled backups run: a duration of at least a minute, so
/// two backups never share a file name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Every(Retention);

impl Every {
    /// The shortest interval.
    const MIN: Duration = Duration::from_mins(1);

    /// The length of time as a [`Duration`].
    pub const fn as_duration(&self) -> Duration {
        self.0.as_duration()
    }
}

impl FromStr for Every {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let every = Self(s.parse()?);
        if every.as_duration() < Self::MIN {
            return Err(format!("{s:?} is too short; back up at most once a minute"));
        }
        Ok(every)
    }
}

impl fmt::Display for Every {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, f)
    }
}

/// `valycheck.toml`: the monitors, receivers, routes, SMTP server, status
/// pages and maintenance windows declared as code.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileConfig {
    /// The `[[monitor]]` tables, in file order, all [`Source::File`].
    pub monitors: Vec<Monitor>,
    /// The `[[receiver]]` and `[[route]]` tables, validated together.
    pub alerting: Alerting,
    /// The `[smtp]` table, which every email receiver sends through; there
    /// is one whenever there is an email receiver.
    pub smtp: Option<Smtp>,
    /// The `[[status_page]]` tables, in file order, with unique slugs.
    pub status_pages: Vec<StatusPage>,
    /// The `[[maintenance]]` tables, in file order, with unique names.
    pub maintenance: Windows,
}

/// The file as written.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileDef {
    #[serde(default)]
    monitor: Vec<Monitor>,
    #[serde(default)]
    receiver: Vec<NamedReceiver>,
    #[serde(default)]
    route: Vec<RouteDef>,
    smtp: Option<Smtp>,
    #[serde(default)]
    status_page: Vec<StatusPage>,
    #[serde(default)]
    maintenance: Vec<Window>,
}

impl FileConfig {
    /// Reads, parses and validates the file at `path`.
    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        let text = std::fs::read_to_string(path);
        Self::from_read(path, text)
    }

    /// [`Self::load`] for async callers: reads the file without blocking
    /// the runtime.
    pub async fn read(path: &Path) -> Result<Self, ConfigError> {
        let text = tokio::fs::read_to_string(path).await;
        Self::from_read(path, text)
    }

    /// Parses and validates `text`, read from `path`.
    fn from_read(path: &Path, text: std::io::Result<String>) -> Result<Self, ConfigError> {
        let text = text.map_err(|source| ConfigError::Read { path: path.to_owned(), source })?;
        Self::parse(&text).map_err(|reason| ConfigError::Invalid { path: path.to_owned(), reason })
    }

    /// Parses and validates the text of a `valycheck.toml`.
    pub fn parse(text: &str) -> Result<Self, String> {
        let def: FileDef = toml::from_str(text).map_err(|e| toml_error(text, &e))?;
        let alerting = Alerting::new(def.receiver, def.route).map_err(|e| e.to_string())?;
        let config = Self {
            monitors: def.monitor,
            alerting,
            smtp: def.smtp,
            status_pages: def.status_page,
            maintenance: def.maintenance.into_iter().collect(),
        };
        config.validate()?;
        Ok(config)
    }

    /// Checks the rules no single monitor can check on its own.
    fn validate(&self) -> Result<(), String> {
        let mut seen = BTreeSet::new();
        for monitor in &self.monitors {
            if !seen.insert(&monitor.id) {
                return Err(format!("monitor name `{}` is used more than once", monitor.name()));
            }
        }
        let mut slugs = BTreeSet::new();
        for page in &self.status_pages {
            if !slugs.insert(&page.slug) {
                return Err(format!("status page slug `{}` is used more than once", page.slug));
            }
            page.check().map_err(|e| format!("status page `{}`: {e}", page.slug))?;
        }
        let mut windows = BTreeSet::new();
        for window in &self.maintenance {
            if !windows.insert(window.name()) {
                let name = window.name();
                return Err(format!("maintenance window name `{name}` is used more than once"));
            }
        }
        if self.smtp.is_none() {
            let mut receivers = self.alerting.receivers().iter();
            if let Some((name, _)) = receivers.find(|(_, r)| matches!(r, Receiver::Email(_))) {
                return Err(format!(
                    "receiver `{name}` sends email, which needs an [smtp] table: there is none"
                ));
            }
        }
        Ok(())
    }
}

/// Why `valycheck.toml` could not be loaded.
#[derive(Debug)]
pub enum ConfigError {
    /// The file could not be read.
    Read {
        /// The file.
        path: PathBuf,
        /// The underlying error.
        source: io::Error,
    },
    /// The file does not parse, or breaks a rule.
    Invalid {
        /// The file.
        path: PathBuf,
        /// What is wrong and where.
        reason: String,
    },
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read { path, source } => write!(f, "cannot read {}: {source}", path.display()),
            Self::Invalid { path, reason } => write!(f, "invalid {}: {reason}", path.display()),
        }
    }
}

impl std::error::Error for ConfigError {
    /// Nothing: each message carries its cause already, so a printer
    /// walking the chain would only say it twice.
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Read { .. } | Self::Invalid { .. } => None,
        }
    }
}

/// How the file monitors changed between two configs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Diff {
    /// Monitors that are new, in the new file's order.
    pub added: Vec<Monitor>,
    /// Monitors whose definition changed, in the new file's order.
    pub changed: Vec<Monitor>,
    /// Monitors that are gone, by id.
    pub removed: Vec<MonitorId>,
}

impl Diff {
    /// Whether nothing changed.
    pub const fn is_empty(&self) -> bool {
        self.added.is_empty() && self.changed.is_empty() && self.removed.is_empty()
    }
}

/// The [`Source::File`] monitors added, changed and removed going from
/// `old` to `new`, matched by id. Other monitors are ignored.
pub fn diff(old: &[Monitor], new: &[Monitor]) -> Diff {
    let file = |monitors: &[Monitor]| -> Vec<Monitor> {
        monitors.iter().filter(|m| m.source == Source::File).cloned().collect()
    };
    let old: BTreeMap<MonitorId, Monitor> =
        file(old).into_iter().map(|m| (m.id.clone(), m)).collect();
    let new = file(new);
    let mut out = Diff::default();
    for monitor in &new {
        match old.get(&monitor.id) {
            None => out.added.push(monitor.clone()),
            Some(prev) if prev != monitor => out.changed.push(monitor.clone()),
            Some(_) => {}
        }
    }
    let kept: BTreeSet<&MonitorId> = new.iter().map(|m| &m.id).collect();
    out.removed = old.into_keys().filter(|id| !kept.contains(id)).collect();
    out
}

/// Reloads the file at `path` into `current` and returns what changed.
///
/// When the file is unreadable or invalid, `current` is left as it was and
/// the error is returned for the caller to log.
pub async fn reload(current: &mut FileConfig, path: &Path) -> Result<Diff, ConfigError> {
    let next = FileConfig::read(path).await?;
    let changes = diff(&current.monitors, &next.monitors);
    *current = next;
    Ok(changes)
}

/// `e` as its line, column, the key it points at and its message. toml's own
/// rendering quotes the whole source line, which can hold a URL's password or
/// token; this keeps the pointer and leaves the values out.
fn toml_error(text: &str, e: &toml::de::Error) -> String {
    let Some(start) = e.span().map(|span| span.start) else {
        return e.message().to_owned();
    };
    let before = text.get(..start).unwrap_or(text);
    let line_start = before.rfind('\n').map_or(0, |i| i.saturating_add(1));
    let line = before.matches('\n').count().saturating_add(1);
    let column = before.get(line_start..).map_or(0, |s| s.chars().count()).saturating_add(1);
    // The key whose value the error points at: what precedes `=` just before it.
    let key = before
        .get(line_start..)
        .and_then(|l| l.trim_end().strip_suffix('='))
        .and_then(|l| l.trim_end().rsplit([' ', '\t', '{', ',']).next())
        .filter(|key| !key.is_empty());
    match key {
        Some(key) => format!("line {line}, column {column}, at `{key}`: {}", e.message()),
        None => format!("line {line}, column {column}: {}", e.message()),
    }
}

#[cfg(test)]
mod tests;
