//! The binary's flags, environment and startup checks, and its `backup`
//! command, run as a process so the environment can be set per case.

use std::{
    fs,
    io::Write,
    net::TcpListener,
    path::Path,
    path::PathBuf,
    process::{Command, Stdio},
};
use tempfile::TempDir;

/// The binary with every `VALYCHECK_*` variable of the test's own
/// environment removed and `env` set.
fn valycheck(env: &[(&str, &str)]) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_valycheck"));
    for (var, _) in std::env::vars().filter(|(var, _)| var.starts_with("VALYCHECK_")) {
        cmd.env_remove(var);
    }
    cmd.envs(env.iter().copied());
    cmd
}

/// Runs `valycheck --check-config <args>` with only `env` set of the
/// `VALYCHECK_*` variables; returns success, stdout and stderr.
fn run(env: &[(&str, &str)], args: &[&str]) -> (bool, String, String) {
    let out = valycheck(env).arg("--check-config").args(args).output().expect("run valycheck");
    let text = |b: Vec<u8>| String::from_utf8(b).expect("utf-8 output");
    (out.status.success(), text(out.stdout), text(out.stderr))
}

fn line(stdout: &str, key: &str) -> String {
    let prefix = format!("{key} = ");
    stdout.lines().find_map(|l| l.strip_prefix(&prefix)).unwrap_or_default().to_owned()
}

/// `text` written to a `valycheck.toml` in a directory deleted when the
/// returned [`TempDir`] is dropped.
fn temp_file(text: &str) -> (TempDir, PathBuf) {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("valycheck.toml");
    fs::write(&path, text).expect("write config");
    (dir, path)
}

#[test]
fn defaults_then_env_then_flags() {
    let cases: [(&str, &str, &str, &str, &str); 4] = [
        // (key, default, env var, env value, flag value)
        ("listen", "127.0.0.1:3001", "VALYCHECK_LISTEN", "0.0.0.0:9000", "[::1]:8080"),
        ("data_dir", "data", "VALYCHECK_DATA_DIR", "/env/data", "/flag/data"),
        ("log", "info", "VALYCHECK_LOG", "debug", "trace"),
        ("retention", "30d", "VALYCHECK_RETENTION", "7d", "48h"),
    ];
    for (key, default, var, env_value, flag_value) in cases {
        let (ok, out, err) = run(&[], &[]);
        assert!(ok, "{err}");
        assert_eq!(line(&out, key), default, "{key} default");

        let (ok, out, err) = run(&[(var, env_value)], &[]);
        assert!(ok, "{err}");
        assert_eq!(line(&out, key), env_value, "{key} from {var}");

        let flag = format!("--{}={flag_value}", key.replace('_', "-"));
        let (ok, out, err) = run(&[(var, env_value)], &[&flag]);
        assert!(ok, "{err}");
        assert_eq!(line(&out, key), flag_value, "{flag} over {var}");
    }
    let (_, out, _) = run(&[("VALYCHECK_BASE_URL", "https://env")], &[]);
    assert_eq!(line(&out, "base_url"), "https://env");
    let (_, out, _) = run(&[("VALYCHECK_BASE_URL", "https://env")], &["--base-url=https://flag"]);
    assert_eq!(line(&out, "base_url"), "https://flag");
}

#[test]
fn config_comes_from_env_or_flag() {
    let (_dir, good) = temp_file(
        "[[monitor]]\nname = \"api\"\ninterval = \"30s\"\ncheck = { tcp = { host = \"h\", port = 1 } }\n",
    );
    let path = good.to_str().expect("utf-8 path");
    let (ok, out, err) = run(&[("VALYCHECK_CONFIG", path)], &[]);
    assert!(ok, "{err}");
    assert_eq!(line(&out, "monitors"), "api");
    let (ok, out, err) =
        run(&[("VALYCHECK_CONFIG", "/nonexistent.toml")], &[&format!("--config={path}")]);
    assert!(ok, "{err}");
    assert_eq!(line(&out, "config"), path);
}

#[test]
fn invalid_file_fails_startup_with_a_pointed_error() {
    let (_dir, bad) = temp_file(
        "[[monitor]]\nname = \"api\"\ninterval = \"soon\"\ncheck = { tcp = { host = \"h\", port = 1 } }\n",
    );
    let path = bad.to_str().expect("utf-8 path");
    let (ok, out, err) = run(&[("VALYCHECK_CONFIG", path)], &[]);
    assert!(!ok);
    assert!(out.is_empty(), "{out}");
    assert!(err.starts_with(&format!("valycheck: invalid {path}: ")), "{err}");
    assert!(err.contains("line 3"), "{err}");
    assert!(err.contains("invalid duration `soon`"), "{err}");
}

#[test]
fn scheduled_backups_need_sqlite() {
    let postgres = "--database-url=postgres://db/valycheck";
    let (ok, _, err) = run(&[], &[postgres]);
    assert!(ok, "{err}");
    let (ok, _, err) = run(&[], &["--backup-interval=1d"]);
    assert!(ok, "{err}");
    let (ok, out, err) = run(&[], &[postgres, "--backup-interval=1d"]);
    assert!(!ok, "{out}");
    assert!(err.contains("VALYCHECK_BACKUP_INTERVAL"), "{err}");
}

#[test]
fn invalid_env_value_fails_startup() {
    let (ok, _, err) = run(&[("VALYCHECK_LISTEN", "nowhere")], &[]);
    assert!(!ok);
    assert!(err.contains("--listen"), "{err}");
    let (ok, _, err) = run(&[("VALYCHECK_BASE_URL", "status.example.com")], &[]);
    assert!(!ok);
    assert!(err.contains("VALYCHECK_BASE_URL"), "{err}");
}

#[test]
fn an_invalid_log_filter_fails_check_config() {
    let (ok, out, err) = run(&[], &["--log=valycheck=nope"]);
    assert!(!ok, "{out}");
    assert!(err.contains("--log"), "{err}");
    let (ok, out, err) = run(&[("VALYCHECK_LOG", "valycheck=nope")], &[]);
    assert!(!ok, "{out}");
    assert!(err.contains("--log") && err.contains("level"), "{err}");
}

#[test]
fn an_unset_smtp_password_variable_fails_check_config() {
    let var = "VALYCHECK_TEST_UNSET_SMTP_PASSWORD";
    let (_dir, config) = temp_file(&format!(
        "[smtp]\nhost = \"mail.example.com\"\nfrom = \"a@example.com\"\n\
         username = \"u\"\npassword_env = \"{var}\"\n"
    ));
    let path = config.to_str().expect("utf-8 path");
    let (ok, out, err) = run(&[("VALYCHECK_CONFIG", path)], &[]);
    assert!(!ok, "{out}");
    assert!(err.contains(var), "{err}");
    let (ok, _, err) = run(&[("VALYCHECK_CONFIG", path), (var, "hunter2")], &[]);
    assert!(ok, "{err}");
}

#[test]
fn a_taken_listen_address_is_named_in_the_startup_error_on_stderr() {
    let taken = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = taken.local_addr().expect("address").to_string();
    let data = tempfile::tempdir().expect("temp dir");
    let data_dir = data.path().to_str().expect("utf-8 path");
    let env = [("VALYCHECK_LISTEN", addr.as_str()), ("VALYCHECK_DATA_DIR", data_dir)];
    let out = valycheck(&env).output().expect("run valycheck");
    assert!(!out.status.success());
    let text = |bytes: Vec<u8>| String::from_utf8(bytes).expect("utf-8 output");
    let (stdout, stderr) = (text(out.stdout), text(out.stderr));
    assert!(stderr.contains(&format!("cannot listen on {addr}")), "{stderr}");
    assert!(stdout.is_empty(), "stdout carries results only: {stdout}");
    // The store was closed on the way out, checkpointing its WAL into the
    // database, so no WAL is left behind.
    assert!(data.path().join("valycheck.db").exists());
    assert!(!data.path().join("valycheck.db-wal").exists(), "the store was not closed");
}

/// `valycheck <args> backup <dest>` with `env` set of the `VALYCHECK_*`
/// variables: the exit code, stdout and stderr.
fn backup(env: &[(&str, &str)], args: &[&str], dest: &Path) -> (Option<i32>, String, String) {
    let out = valycheck(env).args(args).arg("backup").arg(dest).output().expect("run valycheck");
    let text = |bytes: Vec<u8>| String::from_utf8(bytes).expect("utf-8 output");
    (out.status.code(), text(out.stdout), text(out.stderr))
}

/// The documented recovery path as a script sees it: the exit status, the
/// stream and the message, for the copy and for every refusal.
#[tokio::test]
async fn backup_copies_the_database_as_a_command() {
    let data = tempfile::tempdir().expect("temp dir");
    let data_dir = data.path().to_str().expect("utf-8 path");
    let env = [("VALYCHECK_DATA_DIR", data_dir)];
    let database = data.path().join("valycheck.db");
    let dest = data.path().join("copy.db");

    // No path to write to: usage, on stderr.
    let out = valycheck(&env).arg("backup").output().expect("run valycheck");
    let text = |bytes: Vec<u8>| String::from_utf8(bytes).expect("utf-8 output");
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(text(out.stdout), "");
    assert!(text(out.stderr).contains("<PATH>"));

    let (code, out, err) = backup(&env, &[], &dest);
    assert_eq!(code, Some(1));
    assert!(out.is_empty(), "{out}");
    assert_eq!(err, format!("valycheck: no database at {}\n", database.display()));

    // A database with something in it: an admin account, set the
    // documented way, to find in the copy.
    let mut child = valycheck(&env)
        .args(["admin", "set-password", "--username", "admin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start valycheck");
    child.stdin.take().unwrap().write_all(b"correct horse battery\n").unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "{out:?}");

    let (code, out, err) = backup(&env, &[], &dest);
    assert_eq!(code, Some(0), "{err}");
    assert_eq!(out, format!("backed up to {}\n", dest.display()));
    assert!(err.is_empty(), "{err}");
    let copy = valycheck_store::Store::open(&dest).await.unwrap();
    let admin = copy.admin().await.unwrap().expect("the admin, in the copy");
    assert_eq!(admin.username, "admin");
    copy.close().await;

    // The copy is never overwritten.
    let (code, out, err) = backup(&env, &[], &dest);
    assert_eq!(code, Some(1));
    assert!(out.is_empty(), "{out}");
    assert_eq!(err, format!("valycheck: cannot back up to {}: file exists\n", dest.display()));

    // A Postgres store is backed up with its own tools.
    let other = data.path().join("never-written.db");
    let (code, out, err) = backup(&env, &["--database-url=postgres://db/valycheck"], &other);
    assert_eq!(code, Some(1));
    assert!(out.is_empty(), "{out}");
    assert!(err.starts_with("valycheck: ") && err.contains("pg_dump"), "{err}");
    assert!(!other.exists());
}
