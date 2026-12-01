//! Running the binary and reading what it did.

use std::{
    fmt::Write as _,
    fs,
    io::{BufRead, BufReader, Read, Write as _},
    net::SocketAddr,
    path::PathBuf,
    process::{Child, Command, ExitStatus, Stdio},
    sync::{Arc, Mutex},
    time::Duration,
};

use tempfile::TempDir;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    time::{sleep, timeout},
};
use valycheck_core::{Beat, Health, MonitorId, Verdict};
use valycheck_store::Store;

/// An upper bound for every wait.
const PATIENCE: Duration = Duration::from_secs(60);
/// How often a condition is polled.
const POLL: Duration = Duration::from_millis(50);

/// Polls `probe` until it yields a value, for at most [`PATIENCE`].
pub async fn eventually<T>(what: &str, mut probe: impl AsyncFnMut() -> Option<T>) -> T {
    let wait = async {
        loop {
            if let Some(value) = probe().await {
                return value;
            }
            sleep(POLL).await;
        }
    };
    timeout(PATIENCE, wait).await.unwrap_or_else(|_| panic!("timed out waiting for {what}"))
}

/// A `[[monitor]]` table checked every second.
pub fn monitor(name: &str, retries: u8, check: &str) -> String {
    format!(
        "[[monitor]]\nname = \"{name}\"\ninterval = \"1s\"\nretries = {retries}\ncheck = {check}\n\n"
    )
}

/// A temporary directory with the data directory and `valycheck.toml`.
pub struct Sandbox {
    dir: TempDir,
}

impl Sandbox {
    /// A sandbox whose `valycheck.toml` is `config`.
    pub fn new(config: &str) -> Self {
        let sandbox = Self { dir: tempfile::tempdir().unwrap() };
        sandbox.write_config(config);
        sandbox
    }

    pub fn config(&self) -> PathBuf {
        self.dir.path().join("valycheck.toml")
    }

    pub fn data_dir(&self) -> PathBuf {
        self.dir.path().join("data")
    }

    pub fn write_config(&self, config: &str) {
        fs::write(self.config(), config).unwrap();
    }

    /// The binary with every `VALYCHECK_*` variable of the test's own
    /// environment removed and the sandbox's set.
    pub fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_valycheck"));
        for (var, _) in std::env::vars().filter(|(var, _)| var.starts_with("VALYCHECK_")) {
            command.env_remove(var);
        }
        command
            .env("VALYCHECK_DATA_DIR", self.data_dir())
            .env("VALYCHECK_CONFIG", self.config())
            .env("VALYCHECK_LISTEN", "127.0.0.1:0")
            .env("VALYCHECK_LOG", "info");
        command
    }
}

/// A running `valycheck`, killed on drop if it was not stopped.
pub struct Valycheck {
    child: Child,
    /// Where its web server listens.
    pub addr: SocketAddr,
    output: Arc<Mutex<Vec<String>>>,
    sandbox: Sandbox,
}

impl Valycheck {
    /// Starts the binary in `sandbox` with `env` on top, and waits until it
    /// listens.
    pub async fn start(sandbox: Sandbox, env: &[(&str, &str)]) -> Self {
        let mut child = sandbox
            .command()
            .envs(env.iter().copied())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("start valycheck");
        let output = Arc::default();
        collect(child.stdout.take().unwrap(), Arc::clone(&output));
        collect(child.stderr.take().unwrap(), Arc::clone(&output));
        let mut app = Self { child, addr: ([0, 0, 0, 0], 0).into(), output, sandbox };
        app.addr = eventually("valycheck to listen", async || {
            app.lines().iter().find_map(|line| {
                line.split("server.address=").nth(1)?.split_whitespace().next()?.parse().ok()
            })
        })
        .await;
        app
    }

    /// The sandbox it runs in.
    pub const fn sandbox(&self) -> &Sandbox {
        &self.sandbox
    }

    /// Every line it printed so far, stdout and stderr.
    pub fn lines(&self) -> Vec<String> {
        self.output.lock().unwrap().clone()
    }

    /// Its database, opened alongside it.
    pub async fn store(&self) -> Store {
        Store::open(&self.sandbox.data_dir().join("valycheck.db")).await.unwrap()
    }

    /// Sends it `signal`, such as `"HUP"`.
    pub fn signal(&self, signal: &str) {
        let status = Command::new("kill")
            .arg(format!("-{signal}"))
            .arg(self.child.id().to_string())
            .status()
            .unwrap();
        assert!(status.success(), "kill -{signal} failed");
    }

    /// Stops it with SIGTERM and asserts that it exits cleanly.
    pub async fn stop(&mut self) {
        self.signal("TERM");
        let status: ExitStatus =
            eventually("valycheck to exit", async || self.child.try_wait().unwrap()).await;
        assert!(status.success(), "valycheck exited with {status}");
    }

    /// The transitions it logged for `monitor`, as health kinds.
    pub fn transitions(&self, monitor: &str) -> Vec<(String, String)> {
        self.lines().iter().filter_map(|line| transition_in(line, monitor)).collect()
    }

    /// Waits for one beat more than `healths` and asserts that the first
    /// beats of `monitor` had `healths` (as kinds: Up, Pending, Down), that
    /// the transitions logged start with `transitions`, and that the
    /// transitions logged so far are the ones the stored beats imply.
    /// Returns the stored beats, oldest first.
    pub async fn expect(
        &self,
        store: &Store,
        monitor: &str,
        healths: &[&str],
        transitions: &[(&str, &str)],
    ) -> Vec<Beat> {
        let what = format!("{} beats of {monitor}", healths.len().saturating_add(1));
        let beats = eventually(&what, async || {
            let beats = beats(store, monitor).await;
            (beats.len() > healths.len()).then_some(beats)
        })
        .await;
        let kinds: Vec<&str> = beats.iter().map(|beat| kind(beat.health)).collect();
        assert_eq!(kinds[..healths.len()], *healths, "{monitor}: {}", describe(&beats));
        let logged = self.transitions(monitor);
        let logged: Vec<(&str, &str)> =
            logged.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        assert!(logged.starts_with(transitions), "{monitor}: logged {logged:?}");
        assert!(
            implied(&kinds).starts_with(&logged),
            "{monitor}: logged {logged:?}, stored {kinds:?}"
        );
        beats
    }
}

impl Drop for Valycheck {
    fn drop(&mut self) {
        if std::thread::panicking() {
            eprintln!("valycheck output:\n{}", self.lines().join("\n"));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// One line per beat: its health and verdict.
fn describe(beats: &[Beat]) -> String {
    let mut out = String::new();
    for beat in beats {
        let _ = writeln!(out, "  {:?} {:?}", beat.health, beat.outcome.verdict);
    }
    out
}

/// Appends every line read from `pipe` to `lines`, on a thread of its own.
fn collect(pipe: impl Read + Send + 'static, lines: Arc<Mutex<Vec<String>>>) {
    std::thread::spawn(move || {
        for line in BufReader::new(pipe).lines().map_while(Result::ok) {
            lines.lock().unwrap().push(line);
        }
    });
}

/// The transition a scheduler log line reports for `monitor`, if it is one:
/// `... valycheck::scheduler: health changed monitor=api from=Pending { attempt: 1 } to=Down`.
fn transition_in(line: &str, monitor: &str) -> Option<(String, String)> {
    let fields = line.split_once("valycheck::scheduler: health changed ")?.1;
    let tag = format!("monitor={monitor}");
    if !fields.split_whitespace().any(|word| word == tag) {
        return None;
    }
    let field = |name: &str| -> Option<String> {
        let value = fields.split_once(&format!(" {name}="))?.1;
        Some(value.split_whitespace().next()?.to_owned())
    };
    Some((field("from")?, field("to")?))
}

/// The transitions a run of health kinds implies, starting from Up.
fn implied<'a>(kinds: &[&'a str]) -> Vec<(&'a str, &'a str)> {
    let mut prev = "Up";
    let mut out = Vec::new();
    for &kind in kinds {
        if kind != prev {
            out.push((prev, kind));
            prev = kind;
        }
    }
    out
}

/// A health's kind, as the transitions name it.
pub const fn kind(health: Health) -> &'static str {
    match health {
        Health::Up => "Up",
        Health::Pending { .. } => "Pending",
        Health::Down => "Down",
        Health::Maintenance => "Maintenance",
        Health::Paused => "Paused",
    }
}

/// Every stored beat of `monitor`, oldest first.
pub async fn beats(store: &Store, monitor: &str) -> Vec<Beat> {
    let mut beats = store.latest_beats(&MonitorId::new(monitor), 1000).await.unwrap();
    beats.reverse();
    beats
}

/// The reason of a down beat; empty for an up one.
pub fn reason(beat: &Beat) -> &str {
    match &beat.outcome.verdict {
        Verdict::Down { reason } => reason,
        Verdict::Up => "",
    }
}

/// An HTTP response, read whole.
#[derive(Debug)]
pub struct Response {
    pub status: u16,
    /// The status line and headers.
    pub head: String,
    pub body: String,
}

impl Response {
    /// The value of header `name` (lower case), if present.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.head.lines().find_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.eq_ignore_ascii_case(name).then(|| value.trim())
        })
    }
}

/// Sends `method path` with `headers` and `body` to `addr` over HTTP/1.1.
pub async fn request(
    addr: SocketAddr,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> Response {
    let mut text = format!("{method} {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n");
    for (name, value) in headers {
        let _ = write!(text, "{name}: {value}\r\n");
    }
    let _ = write!(text, "Content-Length: {}\r\n\r\n{body}", body.len());
    let mut stream = TcpStream::connect(addr).await.unwrap();
    stream.write_all(text.as_bytes()).await.unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).await.unwrap();
    let (head, body) = response.split_once("\r\n\r\n").unwrap_or((&response, ""));
    let status = head.split_whitespace().nth(1).and_then(|code| code.parse().ok()).unwrap_or(0);
    Response { status, head: head.to_owned(), body: body.to_owned() }
}

/// `GET path`.
pub async fn get(addr: SocketAddr, path: &str, headers: &[(&str, &str)]) -> Response {
    request(addr, "GET", path, headers, "").await
}

/// The admin password the tests log in with.
pub const PASSWORD: &str = "correct horse battery";

/// Runs `valycheck admin set-password` with `password` on standard input.
pub fn set_password(sandbox: &Sandbox, args: &[&str], password: &str) -> (bool, String) {
    let mut child = sandbox
        .command()
        .args(["admin", "set-password"])
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    writeln!(child.stdin.take().unwrap(), "{password}").unwrap();
    let output = child.wait_with_output().unwrap();
    let text = [output.stdout, output.stderr].concat();
    (output.status.success(), String::from_utf8(text).unwrap())
}

/// Logs in with `password`: the status and the session cookie, if any.
pub async fn login(app: &Valycheck, password: &str) -> (u16, Option<String>) {
    let origin = format!("http://{}", app.addr);
    let headers =
        [("Origin", origin.as_str()), ("Content-Type", "application/x-www-form-urlencoded")];
    let form = format!("username=admin&password={}", password.replace(' ', "+"));
    let response = request(app.addr, "POST", "/login", &headers, &form).await;
    (response.status, response.header("set-cookie").map(str::to_owned))
}
