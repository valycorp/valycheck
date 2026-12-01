//! Maintenance windows in the running binary: `valycheck.toml`'s and the
//! web UI's, combined into the one [`Windows`] the scheduler and the
//! dispatcher follow.
//!
//! [`Maintenance::refresh`] re-reads the UI's windows from the store; the
//! web calls it, through [`MaintenanceControl`], after each change, and a
//! SIGHUP brings the file's windows through [`Maintenance::set_file`]. When
//! the store cannot be read, the UI's windows last read stay in force with
//! the file's latest.

use std::sync::Arc;

use tokio::sync::{Mutex, watch};
use valycheck_notify::{Window, Windows};
use valycheck_store::Store;
use valycheck_web::{ControlError, MaintenanceControl, MaintenanceFuture};

/// The windows in force, cheap to clone.
#[derive(Debug, Clone)]
pub struct Maintenance {
    inner: Arc<Inner>,
}

#[derive(Debug)]
struct Inner {
    store: Store,
    /// Held across a refresh, so refreshes run one at a time and the last
    /// one publishes the latest store.
    state: Mutex<State>,
    windows: watch::Sender<Windows>,
}

#[derive(Debug, Default)]
struct State {
    /// The file's windows.
    file: Windows,
    /// The UI's windows, as last read from the store.
    ui: Vec<Window>,
}

impl Maintenance {
    /// The file's windows and those stored, published at once.
    pub async fn start(store: Store, file: Windows) -> Self {
        let state = Mutex::new(State { file, ui: Vec::new() });
        let inner = Inner { store, state, windows: watch::Sender::default() };
        let maintenance = Self { inner: Arc::new(inner) };
        // On failure the file's windows are in force alone; it is logged.
        let _ = maintenance.refresh().await;
        maintenance
    }

    /// A receiver of the windows in force, updated on every change.
    pub fn subscribe(&self) -> watch::Receiver<Windows> {
        self.inner.windows.subscribe()
    }

    /// Replaces the file's windows, as after a reload.
    #[allow(
        clippy::significant_drop_tightening,
        reason = "the lock serializes publishing: held until the windows are sent, so the last \
                  send has the latest store"
    )]
    pub async fn set_file(&self, file: Windows) {
        let mut state = self.inner.state.lock().await;
        if state.file == file {
            return;
        }
        state.file = file;
        // On failure the file's windows are in force anyway; it is logged.
        let _ = self.publish(&mut state).await;
    }

    /// Re-reads the stored windows and publishes them with the file's. A
    /// stored window that no longer parses is logged and left out.
    ///
    /// # Errors
    ///
    /// When the store cannot be read: the stored windows last read stay in
    /// force.
    #[allow(
        clippy::significant_drop_tightening,
        reason = "the lock serializes publishing: held until the windows are sent, so the last \
                  send has the latest store"
    )]
    pub async fn refresh(&self) -> valycheck_store::Result<()> {
        let mut state = self.inner.state.lock().await;
        self.publish(&mut state).await
    }

    /// Publishes `state`'s file windows with the stored ones, re-read; with
    /// those last read when the store cannot be read, which is the error.
    async fn publish(&self, state: &mut State) -> valycheck_store::Result<()> {
        let read = match self.inner.store.windows().await {
            Ok(stored) => {
                state.ui = stored
                    .into_iter()
                    .filter_map(|(id, stored)| {
                        Window::from_stored(&stored)
                            .inspect_err(|e| {
                                tracing::error!(window = id, error = %e, "maintenance window skipped");
                            })
                            .ok()
                    })
                    .collect();
                Ok(())
            }
            Err(e) => {
                tracing::error!(
                    error = %e,
                    "cannot read the maintenance windows, keeping the stored ones last read"
                );
                Err(e)
            }
        };
        let windows: Windows = state.file.iter().chain(&state.ui).cloned().collect();
        self.inner.windows.send_replace(windows);
        read
    }
}

impl MaintenanceControl for Maintenance {
    fn file_windows(&self) -> MaintenanceFuture<'_, Windows> {
        Box::pin(async move { self.inner.state.lock().await.file.clone() })
    }

    fn refresh(&self) -> MaintenanceFuture<'_, Result<(), ControlError>> {
        Box::pin(async move { Self::refresh(self).await.map_err(Into::into) })
    }
}

#[cfg(test)]
mod tests {
    use jiff::Timestamp;

    use super::*;
    use valycheck_store::StoredWindow;

    fn window(name: &str) -> Window {
        Window::once(name, Vec::new(), Timestamp::UNIX_EPOCH, Timestamp::MAX).unwrap()
    }

    fn names(windows: &Windows) -> Vec<&str> {
        windows.iter().map(Window::name).collect()
    }

    #[tokio::test]
    async fn the_files_windows_come_first_then_the_stored_ones() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("valycheck.db")).await.unwrap();
        let maintenance =
            Maintenance::start(store.clone(), std::iter::once(window("file")).collect()).await;
        let windows = maintenance.subscribe();
        assert_eq!(names(&windows.borrow()), ["file"]);

        let stored = StoredWindow {
            name: "ui".into(),
            matchers: vec!["bad matcher".into(), "team=db".into()],
            starts_at: Timestamp::UNIX_EPOCH,
            ends_at: Timestamp::MAX,
        };
        store.insert_window(&stored).await.unwrap();
        store
            .insert_window(&StoredWindow { name: "ok".into(), matchers: Vec::new(), ..stored })
            .await
            .unwrap();
        maintenance.refresh().await.unwrap();
        // The one with a bad matcher is skipped.
        assert_eq!(names(&windows.borrow()), ["file", "ok"]);

        maintenance.set_file(std::iter::once(window("reloaded")).collect()).await;
        assert_eq!(names(&windows.borrow()), ["reloaded", "ok"]);
        store.close().await;
    }

    #[tokio::test]
    async fn without_the_store_the_files_windows_still_apply() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("valycheck.db")).await.unwrap();
        let ok = StoredWindow {
            name: "ok".into(),
            matchers: Vec::new(),
            starts_at: Timestamp::UNIX_EPOCH,
            ends_at: Timestamp::MAX,
        };
        store.insert_window(&ok).await.unwrap();
        let maintenance =
            Maintenance::start(store.clone(), std::iter::once(window("file")).collect()).await;
        let windows = maintenance.subscribe();
        store.close().await;

        // A reload while the store is unreadable: the new file windows, with
        // the stored ones last read.
        maintenance.set_file(std::iter::once(window("reloaded")).collect()).await;
        assert_eq!(names(&windows.borrow()), ["reloaded", "ok"]);
        assert!(maintenance.refresh().await.is_err());
        assert_eq!(names(&windows.borrow()), ["reloaded", "ok"]);

        // At start, the file's windows apply alone.
        let fresh = Maintenance::start(store, std::iter::once(window("file")).collect()).await;
        assert_eq!(names(&fresh.subscribe().borrow()), ["file"]);
    }
}
