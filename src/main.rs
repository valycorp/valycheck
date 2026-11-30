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

use std::{error::Error, path::Path, process::ExitCode};

use clap::Parser;
use tracing_subscriber::EnvFilter;
use valycheck_store::{Database, Store};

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
    // Before `--check-config`, so it refuses what startup would refuse.
    if let Err(err) = backup::check(&settings) {
        return fail(&err);
    }
    if settings.check_config {
        print!("{}", settings.summary(&file));
        return ExitCode::SUCCESS;
    }
    if let Err(err) = EnvFilter::try_new(&settings.log)
        .map(|filter| tracing_subscriber::fmt().with_env_filter(filter).init())
    {
        return fail(&format!("invalid log filter {:?}: {err}", settings.log));
    }
    // The one TLS provider for every rustls user (HTTP checks, receivers);
    // an error only means one is installed already.
    let _ = rustls::crypto::ring::default_provider().install_default();
    match app::run(settings, file) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            tracing::error!("{err}");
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
    let AdminCommand::SetPassword { username } = action else {
        return match disable_totp(settings) {
            Ok(true) => {
                println!("two-factor authentication is off for the admin");
                ExitCode::SUCCESS
            }
            Ok(false) => {
                println!("two-factor authentication was already off");
                ExitCode::SUCCESS
            }
            Err(err) => fail(&err),
        };
    };
    let result = admin::read_password()
        .map_err(Box::<dyn Error>::from)
        .and_then(|password| set_password(settings, username.as_deref(), password));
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
    password: String,
) -> Result<String, Box<dyn Error>> {
    let store = app::open_store(settings).await?;
    let result = admin::set_password(&store, username, password).await;
    store.close().await;
    result
}

/// Turns the admin's TOTP off; false when it was off already.
#[tokio::main(flavor = "current_thread")]
async fn disable_totp(settings: &Settings) -> Result<bool, Box<dyn Error>> {
    let database = settings.database();
    if let Database::Sqlite(path) = &database
        && !path.exists()
    {
        return Err(format!("no database at {}", path.display()).into());
    }
    let store = Store::connect(&database).await?;
    let result = store.disable_totp().await;
    store.close().await;
    Ok(result?)
}
