//! valycheck: a self-hosted uptime monitor.
#![forbid(unsafe_code)]

mod admin;
mod app;
mod backup;
mod config;
mod control;
mod jobs;
mod maintenance;
mod scheduler;
mod store;

use std::{error::Error, path::Path, process::ExitCode};

use clap::Parser;
use valycheck_notify::Mailer;
use valycheck_store::{Database, Store};
use zeroize::Zeroizing;

use crate::config::{AdminCommand, Command, Settings};

fn main() -> ExitCode {
    let settings = Settings::parse();
    match &settings.command {
        Some(Command::Admin { action }) => return admin_command(&settings, action),
        Some(Command::Backup { path }) => return backup_command(&settings, path),
        None => {}
    }
    let file = match settings.load_file() {
        Ok(file) => file,
        Err(err) => return fail(&err),
    };
    // The one TLS provider for every rustls user (HTTP checks, receivers);
    // an error only means one is installed already.
    let _ = rustls::crypto::ring::default_provider().install_default();
    // Before `--check-config`, so it refuses what startup would refuse.
    if let Err(err) = backup::check(&settings) {
        return fail(&err);
    }
    // Built again by alerting at startup; built here for the password it
    // reads from the environment.
    if let Some(Err(err)) = file.smtp.as_ref().map(Mailer::new) {
        return fail(&err);
    }
    if settings.check_config {
        print!("{}", settings.summary(&file));
        return ExitCode::SUCCESS;
    }
    // Diagnostics and errors go to stderr wherever in startup they come
    // from, like the ones before the subscriber; stdout carries only
    // results (`--check-config`, `backup`, `admin`).
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(settings.log.env_filter())
        .init();
    match app::run(settings, file) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            tracing::error!(error = %err, "valycheck stopped");
            ExitCode::FAILURE
        }
    }
}

/// Prints `err` the way every startup failure is printed.
fn fail(err: &dyn std::fmt::Display) -> ExitCode {
    eprintln!("valycheck: {err}");
    ExitCode::FAILURE
}

/// Runs `valycheck backup <path>` against the SQLite store.
fn backup_command(settings: &Settings, path: &Path) -> ExitCode {
    match backup::once(&settings.database(), path) {
        Ok(()) => {
            println!("backed up to {}", path.display());
            ExitCode::SUCCESS
        }
        Err(err) => fail(&err),
    }
}

/// Runs `valycheck admin <action>` against the store.
fn admin_command(settings: &Settings, action: &AdminCommand) -> ExitCode {
    match action {
        AdminCommand::SetPassword { username } => {
            set_password_command(settings, username.as_deref())
        }
        AdminCommand::DisableTotp => disable_totp_command(settings),
    }
}

/// Runs `valycheck admin disable-totp`.
fn disable_totp_command(settings: &Settings) -> ExitCode {
    match disable_totp(settings) {
        Ok(true) => {
            println!("two-factor authentication is off for the admin");
            ExitCode::SUCCESS
        }
        Ok(false) => {
            println!("two-factor authentication was already off");
            ExitCode::SUCCESS
        }
        Err(err) => fail(&err),
    }
}

/// Runs `valycheck admin set-password`, reading the password from
/// standard input.
fn set_password_command(settings: &Settings, username: Option<&str>) -> ExitCode {
    let result = admin::read_password()
        .map_err(Box::<dyn Error>::from)
        .and_then(|password| set_password(settings, username, password));
    match result {
        Ok(username) => {
            println!("password set for admin `{username}`; every login session has ended");
            ExitCode::SUCCESS
        }
        Err(err) => fail(&err),
    }
}

#[tokio::main(flavor = "current_thread")]
async fn set_password(
    settings: &Settings,
    username: Option<&str>,
    password: Zeroizing<String>,
) -> Result<String, Box<dyn Error>> {
    let store = store::open_store(settings).await?;
    let result = admin::set_password(&store, username, password).await;
    store.close().await;
    result
}

/// Turns the admin's TOTP off; false when it was off already.
#[tokio::main(flavor = "current_thread")]
async fn disable_totp(settings: &Settings) -> Result<bool, Box<dyn Error>> {
    let store = match settings.database() {
        Database::Sqlite(path) => store::open_existing_sqlite(&path).await?,
        database @ Database::Postgres(_) => Store::connect(&database).await?,
    };
    let result = store.disable_totp().await;
    store.close().await;
    Ok(result?)
}
