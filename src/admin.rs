//! `valycheck admin set-password`: sets the admin account's password from the
//! command line, for a first setup without the browser or a lost password.

use std::{
    error::Error,
    io::{self, BufRead, IsTerminal, Write},
};

use valycheck_store::{Admin, Store};
use valycheck_web::{check_credentials, hash_password};

/// Reads the new password as one line from standard input. On a terminal it
/// prompts (the input is not hidden) and asks twice.
///
/// # Errors
///
/// When standard input ends first, or the two entries differ.
pub fn read_password() -> io::Result<String> {
    let interactive = io::stdin().is_terminal();
    let password = read_line(interactive.then_some("New password (shown as typed): "))?;
    if interactive && read_line(Some("Again: "))? != password {
        return Err(io::Error::other("the passwords do not match"));
    }
    Ok(password)
}

/// One line of standard input without its line ending, after `prompt`.
fn read_line(prompt: Option<&str>) -> io::Result<String> {
    if let Some(prompt) = prompt {
        eprint!("{prompt}");
        io::stderr().flush()?;
    }
    let mut line = String::new();
    if io::stdin().lock().read_line(&mut line)? == 0 {
        return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "no password on standard input"));
    }
    let line = line.strip_suffix('\n').unwrap_or(&line);
    Ok(line.strip_suffix('\r').unwrap_or(line).to_owned())
}

/// Makes `password` the admin's password, under `username` or the current
/// admin's name, and ends every login session. Returns the username.
///
/// # Errors
///
/// When there is no admin and no `username`, the credentials break the
/// setup page's rules, or the store fails.
pub async fn set_password(
    store: &Store,
    username: Option<&str>,
    password: String,
) -> Result<String, Box<dyn Error>> {
    let username = match username {
        Some(name) => name.trim().to_owned(),
        None => store
            .admin()
            .await?
            .map(|admin| admin.username)
            .ok_or("there is no admin yet: name one with --username")?,
    };
    check_credentials(&username, &password)?;
    let password_hash = tokio::task::spawn_blocking(move || hash_password(&password))
        .await?
        .map_err(|e| format!("cannot hash the password: {e}"))?;
    store.replace_admin(&Admin { username: username.clone(), password_hash }).await?;
    Ok(username)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PASSWORD: &str = "correct horse battery";

    async fn store() -> (Store, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        (Store::open(&dir.path().join("valycheck.db")).await.unwrap(), dir)
    }

    #[tokio::test]
    async fn the_first_admin_needs_a_username() {
        let (store, _dir) = store().await;
        let err = set_password(&store, None, PASSWORD.to_owned()).await.unwrap_err();
        assert!(err.to_string().contains("--username"), "{err}");
        assert_eq!(store.admin().await.unwrap(), None);
    }

    #[tokio::test]
    async fn the_setup_rules_apply() {
        let (store, _dir) = store().await;
        let err = set_password(&store, Some("root"), "short".to_owned()).await.unwrap_err();
        assert!(err.to_string().contains("12 characters"), "{err}");
        let err = set_password(&store, Some("  "), PASSWORD.to_owned()).await.unwrap_err();
        assert!(err.to_string().contains("username"), "{err}");
        assert_eq!(store.admin().await.unwrap(), None);
    }

    #[tokio::test]
    async fn the_password_is_hashed_and_the_name_kept() {
        let (store, _dir) = store().await;
        assert_eq!(
            set_password(&store, Some(" root "), PASSWORD.to_owned()).await.unwrap(),
            "root"
        );
        let first = store.admin().await.unwrap().unwrap();
        assert!(first.password_hash.starts_with("$argon2id$"), "{first:?}");

        assert_eq!(set_password(&store, None, PASSWORD.to_owned()).await.unwrap(), "root");
        let second = store.admin().await.unwrap().unwrap();
        assert_eq!(second.username, "root");
        // A fresh salt every time.
        assert_ne!(second.password_hash, first.password_hash);
    }
}
