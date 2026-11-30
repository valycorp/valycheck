//! Throwaway Docker containers for the database and MQTT checks' tests.
//!
//! The tests that use them are `#[ignore]`d, so `ops test` needs no Docker;
//! `ops qa` (and so CI) runs them through `test-ignored`. Without a Docker
//! daemon such a test is skipped, saying so, except under CI (`CI` set),
//! where that is a failure.

use std::{future::Future, process::Command, time::Duration};

use tokio::time::{Instant, sleep};
use valycheck_core::{Outcome, Verdict};

/// How long a container may take to accept connections once started.
const READY_WITHIN: Duration = Duration::from_secs(120);

/// A running container, removed on drop.
pub(crate) struct Container {
    id: String,
    /// `127.0.0.1:<port>`, where the container's port is published.
    pub addr: String,
}

impl Container {
    /// Starts `image` with `env` and the command `args`, publishing
    /// `port` on a free loopback port. `None` when there is no Docker
    /// daemon and the test should be skipped.
    pub(crate) fn start(image: &str, port: u16, env: &[&str], args: &[&str]) -> Option<Self> {
        if docker(&["version"]).is_err() {
            assert!(
                std::env::var_os("CI").is_none(),
                "CI must run this test, but Docker is unavailable"
            );
            eprintln!("skipped: no Docker daemon to run {image}");
            return None;
        }
        let mut run = vec!["run", "--detach", "--rm", "--publish"];
        let publish = format!("127.0.0.1::{port}");
        run.push(&publish);
        for var in env {
            run.extend(["--env", var]);
        }
        run.push(image);
        run.extend(args);
        let id = docker(&run).unwrap();
        let mut container = Self { id, addr: String::new() };
        let mapped = docker(&["port", &container.id, &format!("{port}/tcp")]).unwrap();
        container.addr =
            mapped.lines().find(|line| line.starts_with("127.0.0.1:")).unwrap().to_owned();
        Some(container)
    }
}

impl Container {
    /// Runs the command `args` inside the container; panics when it fails.
    pub(crate) fn exec(&self, args: &[&str]) {
        let mut exec = vec!["exec", self.id.as_str()];
        exec.extend(args);
        docker(&exec).unwrap();
    }
}

impl Drop for Container {
    fn drop(&mut self) {
        let _ = docker(&["rm", "--force", &self.id]);
    }
}

/// Runs `docker args`, returning its trimmed stdout or why it failed.
fn docker(args: &[&str]) -> Result<String, String> {
    let output = Command::new("docker").args(args).output().map_err(|e| e.to_string())?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).into_owned())
    }
}

/// Runs `check` until it is up, as a freshly started server takes a while
/// to accept connections; panics with the last outcome after [`READY_WITHIN`].
pub(crate) async fn until_up<F: Future<Output = Outcome>>(check: impl Fn() -> F) -> Outcome {
    let start = Instant::now();
    loop {
        let outcome = check().await;
        if outcome.verdict == Verdict::Up {
            return outcome;
        }
        assert!(start.elapsed() < READY_WITHIN, "never up: {outcome:?}");
        sleep(Duration::from_millis(500)).await;
    }
}
