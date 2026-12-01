//! The binary's flags, environment and startup checks, run as a process so the
//! environment can be set per case.

use std::{fs, path::PathBuf, process::Command};

const VARS: [&str; 9] = [
    "VALYCHECK_DATA_DIR",
    "VALYCHECK_LISTEN",
    "VALYCHECK_LOG",
    "VALYCHECK_BASE_URL",
    "VALYCHECK_TRUSTED_PROXIES",
    "VALYCHECK_CONFIG",
    "VALYCHECK_RETENTION",
    "VALYCHECK_SECURE_COOKIE",
    "VALYCHECK_METRICS_TOKEN",
];

/// Runs `valycheck --check-config <args>` with only `env` set of the
/// `VALYCHECK_*` variables; returns success, stdout and stderr.
fn run(env: &[(&str, &str)], args: &[&str]) -> (bool, String, String) {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_valycheck"));
    for var in VARS {
        cmd.env_remove(var);
    }
    cmd.envs(env.iter().copied()).arg("--check-config").args(args);
    let out = cmd.output().expect("run valycheck");
    let text = |b: Vec<u8>| String::from_utf8(b).expect("utf-8 output");
    (out.status.success(), text(out.stdout), text(out.stderr))
}

fn line(stdout: &str, key: &str) -> String {
    let prefix = format!("{key} = ");
    stdout.lines().find_map(|l| l.strip_prefix(&prefix)).unwrap_or_default().to_owned()
}

fn temp_file(name: &str, text: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("valycheck-cli-{}-{name}", std::process::id()));
    fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join("valycheck.toml");
    fs::write(&path, text).expect("write config");
    path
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
    let good = temp_file(
        "good",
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
    let bad = temp_file(
        "bad",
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
