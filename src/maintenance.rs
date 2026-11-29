//! Maintenance windows in the running binary: `valycheck.toml`'s and the
//! web UI's, combined into the one [`Windows`] the scheduler and the
//! dispatcher follow.
//!
//! [`Maintenance::refresh`] re-reads the UI's windows from the store; the
//! web calls it, through [`MaintenanceControl`], after each change, and a
//! SIGHUP brings the file's windows through [`Maintenance::set_file`].

use std::sync::Arc;

use tokio::sync::{Mutex, watch};
use valycheck_notify::{Window, Windows};
use valycheck_store::Store;
use valycheck_web::{MaintenanceControl, MaintenanceFuture};

/// The windows in force, cheap to clone.
#[derive(Debug, Clone)]
pub struct Maintenance {
    inner: Arc<Inner>,
}

#[derive(Debug)]
struct Inner {
    store: Store,
    /// The file's windows. Held across a refresh, so refreshes run one at a
    /// time and the last one publishes the latest store.
    file: Mutex<Windows>,
    windows: watch::Sender<Windows>,
}

impl Maintenance {
    /// The file's windows and those stored, published at once.
    pub async fn start(store: Store, file: Windows) -> Self {
        let inner = Inner { store, file: Mutex::new(file), windows: watch::Sender::default() };
        let maintenance = Self { inner: Arc::new(inner) };
        maintenance.refresh().await;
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
        let mut current = self.inner.file.lock().await;
        if *current == file {
            return;
        }
        *current = file;
        self.publish(&current).await;
    }

    /// Re-reads the stored windows and publishes them with the file's. A
    /// stored window that no longer parses is logged and left out; when the
    /// store cannot be read the windows in force stay.
    #[allow(
        clippy::significant_drop_tightening,
        reason = "the lock serializes publishing: held until the windows are sent, so the last \
                  send has the latest store"
    )]
    pub async fn refresh(&self) {
        let file = self.inner.file.lock().await;
        self.publish(&file).await;
    }

    async fn publish(&self, file: &Windows) {
        let stored = match self.inner.store.windows().await {
            Ok(stored) => stored,
            Err(e) => {
                tracing::error!(
                    "cannot read the maintenance windows, keeping the current ones: {e}"
                );
                return;
            }
        };
        let ui = stored.into_iter().filter_map(|(id, stored)| {
            Window::from_stored(&stored)
                .inspect_err(|e| tracing::error!(window = id, "maintenance window skipped: {e}"))
                .ok()
        });
        let windows: Windows = file.iter().cloned().chain(ui).collect();
        self.inner.windows.send_replace(windows);
    }
}

impl MaintenanceControl for Maintenance {
    fn file_windows(&self) -> MaintenanceFuture<'_, Windows> {
        Box::pin(async move { self.inner.file.lock().await.clone() })
    }

    fn refresh(&self) -> MaintenanceFuture<'_, ()> {
        Box::pin(Self::refresh(self))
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
        maintenance.refresh().await;
        // The one with a bad matcher is skipped.
        assert_eq!(names(&windows.borrow()), ["file", "ok"]);

        maintenance.set_file(std::iter::once(window("reloaded")).collect()).await;
        assert_eq!(names(&windows.borrow()), ["reloaded", "ok"]);
        store.close().await;
    }
}
