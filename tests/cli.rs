//! The binary's flags, environment and startup checks, run as a process so the
//! environment can be set per case.

use std::{fs, net::TcpListener, path::PathBuf, process::Command};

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
fn a_taken_listen_address_is_named_in_the_startup_error() {
    let taken = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = taken.local_addr().expect("address").to_string();
    let data = tempfile::tempdir().expect("temp dir");
    let data_dir = data.path().to_str().expect("utf-8 path");
    let env = [("VALYCHECK_LISTEN", addr.as_str()), ("VALYCHECK_DATA_DIR", data_dir)];
    let out = valycheck(&env).output().expect("run valycheck");
    assert!(!out.status.success());
    let output = String::from_utf8_lossy(&out.stdout) + String::from_utf8_lossy(&out.stderr);
    assert!(output.contains(&format!("cannot listen on {addr}")), "{output}");
}
