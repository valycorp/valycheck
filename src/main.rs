//! valycheck: a self-hosted uptime monitor.
#![forbid(unsafe_code)]

mod config;

use std::process::ExitCode;

use clap::Parser;

use crate::config::Settings;

fn main() -> ExitCode {
    let settings = Settings::parse();
    let file = match settings.load_file() {
        Ok(file) => file,
        Err(err) => {
            eprintln!("valycheck: {err}");
            return ExitCode::FAILURE;
        }
    };
    if settings.check_config {
        print!("{}", settings.summary(&file));
    }
    ExitCode::SUCCESS
}
