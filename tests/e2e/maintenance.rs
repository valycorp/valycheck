//! Maintenance end to end: a monitor that is down inside a window stays in
//! maintenance and alerts nobody, then goes down and alerts once the window
//! ends.

use std::time::Duration;

use jiff::Timestamp;

use crate::{
    fixtures,
    harness::{Sandbox, Valycheck, beats, eventually, kind, monitor},
};

#[tokio::test(flavor = "multi_thread")]
async fn a_monitor_in_a_window_alerts_nobody_and_resumes_after() {
    let port = fixtures::closed_port().await;
    let now = Timestamp::now();
    let start = now.checked_sub(Duration::from_hours(1)).unwrap();
    // Long enough to cover the app's start and the monitors' first beats on
    // a loaded machine.
    let end = now.checked_add(Duration::from_secs(10)).unwrap();
    let check = format!("{{ tcp = {{ host = \"127.0.0.1\", port = {port} }} }}");
    let config = format!(
        "{}{}[[maintenance]]\nname = \"upgrade\"\nmatchers = [\"monitor = api\"]\n\
         once = {{ start = \"{start}\", end = \"{end}\" }}\n",
        monitor("api", 0, &check),
        monitor("other", 0, &check),
    );
    let mut app = Valycheck::start(Sandbox::new(&config), &[]).await;
    let store = app.store().await;

    // Down after the window, and alerting.
    let alert = eventually("an alert for api", async || {
        let history = store.alert_history(10).await.unwrap();
        history.into_iter().find(|a| a.monitor.as_str() == "api")
    })
    .await;
    assert!(alert.started_at >= end, "fired at {} in the window ending {end}", alert.started_at);

    let api = beats(&store, "api").await;
    let kinds: Vec<(&str, bool)> =
        api.iter().map(|beat| (kind(beat.health), beat.at < end)).collect();
    // Every beat in the window is in maintenance, every one after it down.
    assert!(kinds.contains(&("Maintenance", true)), "{kinds:?}");
    assert!(kinds.iter().all(|&(health, inside)| (health == "Maintenance") == inside), "{kinds:?}");
    assert_eq!(app.transitions("api").first(), Some(&("Up".to_owned(), "Down".to_owned())));
    // The monitor the window does not cover went down at once.
    let other = beats(&store, "other").await;
    assert_eq!(other.first().map(|beat| kind(beat.health)), Some("Down"));
    assert!(other.first().unwrap().at < end, "{other:?}");
    app.stop().await;
    store.close().await;
}
