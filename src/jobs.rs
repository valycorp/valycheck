//! The store's upkeep: rollups and retention, on a fixed schedule.

use std::time::{Duration, Instant};

use jiff::Timestamp;
use tokio::time::MissedTickBehavior;
use tokio_util::sync::CancellationToken;
use valycheck_store::Store;
use valycheck_web::Metrics;

/// How often beats are rolled up and old data pruned.
const EVERY: Duration = Duration::from_mins(1);

/// Rolls beats up and prunes past `retention` now and then every minute,
/// until `shutdown`. Both steps are idempotent, so a run cut short by
/// shutdown loses nothing: its open transaction rolls back and the next start
/// picks up at the watermarks.
pub async fn upkeep(
    store: Store,
    retention: Duration,
    metrics: Metrics,
    shutdown: CancellationToken,
) {
    let mut ticks = tokio::time::interval(EVERY);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            () = shutdown.cancelled() => return,
            _ = ticks.tick() => {}
        }
        tokio::select! {
            () = shutdown.cancelled() => return,
            () = run_once(&store, retention, &metrics, Timestamp::now()) => {}
        }
    }
}

/// One rollup then one prune at `now`; a failure is logged and the next
/// run tries again.
async fn run_once(store: &Store, retention: Duration, metrics: &Metrics, now: Timestamp) {
    let started = Instant::now();
    let rolled = store.roll_up(now).await;
    metrics.observe_store_query("roll_up", started.elapsed());
    match rolled {
        Ok(report) => tracing::debug!(?report, "rolled up"),
        Err(e) => tracing::error!(error = %e, "rollup failed"),
    }
    let started = Instant::now();
    let pruned = store.prune(now, retention).await;
    metrics.observe_store_query("prune", started.elapsed());
    match pruned {
        Ok(report) => tracing::debug!(?report, "pruned"),
        Err(e) => tracing::error!(error = %e, "pruning failed"),
    }
}

#[cfg(test)]
mod tests {
    use valycheck_core::{
        Beat, Check, Health, Labels, Monitor, MonitorId, Outcome, Source, TcpCheck, Verdict,
    };
    use valycheck_store::ChartRange;

    use super::*;

    #[tokio::test]
    async fn a_run_rolls_old_beats_up_and_prunes_them() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("valycheck.db")).await.unwrap();
        let monitor = Monitor::new(valycheck_core::MonitorParts {
            id: MonitorId::new("db"),
            name: "db".to_owned(),
            interval: "1m".parse().unwrap(),
            retries: 0,
            labels: Labels::new(),
            source: Source::File,
            badges: false,
            check: Check::Tcp(TcpCheck { host: "127.0.0.1".parse().unwrap(), port: 9 }),
        })
        .unwrap();
        store.insert_monitor(&monitor).await.unwrap();
        let at: Timestamp = "2026-01-01T00:00:30Z".parse().unwrap();
        let outcome = Outcome { verdict: Verdict::Up, latency: None, cert_expires_at: None };
        let beat = Beat { monitor: monitor.id.clone(), at, outcome, health: Health::Up };
        store.append_beat(&beat).await.unwrap();

        let metrics = Metrics::default();
        let now: Timestamp = "2026-01-03T00:00:00Z".parse().unwrap();
        run_once(&store, Duration::from_hours(24), &metrics, now).await;

        assert_eq!(store.latest_beats(&monitor.id, 10).await.unwrap(), []);
        let hourly = store.rollups(&monitor.id, ChartRange::Week, now).await.unwrap();
        assert_eq!(hourly.iter().map(|b| b.rollup.up).sum::<u32>(), 1);
        let text = metrics.encode().unwrap();
        assert!(text.contains("query=\"roll_up\""), "{text}");
        assert!(text.contains("query=\"prune\""), "{text}");
        store.close().await;
    }

    #[tokio::test]
    async fn upkeep_stops_on_shutdown() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("valycheck.db")).await.unwrap();
        let shutdown = CancellationToken::new();
        let job = tokio::spawn(upkeep(store.clone(), EVERY, Metrics::default(), shutdown.clone()));
        shutdown.cancel();
        tokio::time::timeout(Duration::from_secs(10), job).await.unwrap().unwrap();
        store.close().await;
    }
}
