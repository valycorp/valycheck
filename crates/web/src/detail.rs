//! `GET /monitors/{id}`: one monitor's detail page, and the fragments its
//! range switch and pager load.
//!
//! The charts come from the rollup tables only ([`Store::rollups`]), so
//! switching ranges never scans raw beats; the beats table reads the latest
//! raw beats, a page at a time. The page follows the event stream for its
//! monitor (`/monitors/events?monitor=…`), see [`live`].

use axum::Router;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::sse::Event as SseEvent;
use axum::routing::get;
use jiff::Timestamp;
use maud::Markup;
use serde::Deserialize;
use valycheck_core::{Beat, Event, Monitor, MonitorId};
use valycheck_store::{ChartRange, Store};

use crate::views::charts::Bucket;
use crate::views::monitor_detail::{
    self, BEAT_EVENT, BeatsPage, Charts, Current, Detail, STATUS_EVENT,
};
use crate::{AppState, list, views};

/// Beats per page of the beats table.
pub(crate) const PAGE_SIZE: u32 = 25;
/// The last page the pager reaches. Each page reads every beat before it,
/// so this bounds the query (10 000 beats).
pub(crate) const MAX_PAGE: u32 = 400;

/// The detail routes.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/monitors/{id}", get(detail))
        .route("/monitors/{id}/charts", get(charts))
        .route("/monitors/{id}/beats", get(beats))
}

/// The span a detail chart shows, and how it is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Range {
    /// The last 24 hours, in 15-minute bars from minutely rollups.
    #[default]
    Day,
    /// The last 7 days, in 2-hour bars from hourly rollups.
    Week,
    /// The last 30 days, in 8-hour bars from hourly rollups.
    Month,
}

impl Range {
    /// Every range, in the order the switch shows them.
    pub const ALL: [Self; 3] = [Self::Day, Self::Week, Self::Month];

    /// The range named `param` in a query string; `None` for any other text.
    pub fn parse(param: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|range| range.param() == param)
    }

    /// How the range is written in a query string.
    pub const fn param(self) -> &'static str {
        match self {
            Self::Day => "24h",
            Self::Week => "7d",
            Self::Month => "30d",
        }
    }

    /// The store's range the buckets are read from.
    const fn chart_range(self) -> ChartRange {
        match self {
            Self::Day => ChartRange::Day,
            Self::Week => ChartRange::Week,
            Self::Month => ChartRange::Month,
        }
    }

    /// Seconds per bar, a multiple of the store's bucket width that divides
    /// a day, so bars stay aligned to UTC.
    const fn bar_seconds(self) -> i64 {
        match self {
            Self::Day => 15 * 60,
            Self::Week => 2 * 3600,
            Self::Month => 8 * 3600,
        }
    }

    /// Bars per chart: together they span the range.
    const fn bars(self) -> i64 {
        match self {
            Self::Day => 96,
            Self::Week => 84,
            Self::Month => 90,
        }
    }
}

/// The query of the page and its fragments. Values are read leniently: an
/// unknown range is the default one and a bad page the first.
#[derive(Debug, Default, Deserialize)]
struct PageQuery {
    range: Option<String>,
    page: Option<String>,
}

impl PageQuery {
    fn range(&self) -> Range {
        self.range.as_deref().and_then(Range::parse).unwrap_or_default()
    }

    fn page(&self) -> u32 {
        self.page.as_deref().and_then(|p| p.parse().ok()).unwrap_or(1).clamp(1, MAX_PAGE)
    }
}

type Answer = Result<Markup, (StatusCode, Markup)>;

fn internal(e: &valycheck_store::Error) -> (StatusCode, Markup) {
    tracing::error!(error = %e, "cannot show a monitor");
    views::error_page(StatusCode::INTERNAL_SERVER_ERROR, "Something went wrong on our side.")
}

async fn load(store: &Store, id: &MonitorId) -> Result<Monitor, (StatusCode, Markup)> {
    match store.monitor(id).await {
        Ok(Some(monitor)) => Ok(monitor),
        Ok(None) => Err(views::error_page(StatusCode::NOT_FOUND, "There is no such monitor.")),
        Err(e) => Err(internal(&e)),
    }
}

/// `GET /monitors/{id}?range=…&page=…`: the whole page.
async fn detail(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<PageQuery>,
) -> Answer {
    let id = MonitorId::new(id);
    let monitor = load(&state.store, &id).await?;
    let now = Timestamp::now();
    let result = async {
        let current = current(&state.store, &id).await?;
        let charts = read_charts(&state.store, &id, query.range(), now).await?;
        let beats = read_beats(&state.store, &id, query.page()).await?;
        Ok::<_, valycheck_store::Error>((current, charts, beats))
    };
    let (current, charts, beats) = result.await.map_err(|e| internal(&e))?;
    Ok(monitor_detail::page(&Detail {
        monitor: &monitor,
        current: &current,
        charts: &charts,
        beats: &beats,
        now,
    }))
}

/// `GET /monitors/{id}/charts?range=…`: the charts of one range, from
/// rollups only.
async fn charts(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<PageQuery>,
) -> Answer {
    let id = MonitorId::new(id);
    let monitor = load(&state.store, &id).await?;
    let charts = read_charts(&state.store, &id, query.range(), Timestamp::now())
        .await
        .map_err(|e| internal(&e))?;
    Ok(monitor_detail::charts(&monitor.id, &charts))
}

/// `GET /monitors/{id}/beats?page=…`: one page of the beats table.
async fn beats(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<PageQuery>,
) -> Answer {
    let id = MonitorId::new(id);
    let monitor = load(&state.store, &id).await?;
    let beats = read_beats(&state.store, &id, query.page()).await.map_err(|e| internal(&e))?;
    Ok(monitor_detail::beats(&monitor.id, &beats))
}

/// The monitor's stored health and latest beat.
async fn current(store: &Store, id: &MonitorId) -> valycheck_store::Result<Current> {
    let health = store.state(id).await?;
    let latest = store.latest_beats(id, 1).await?.into_iter().next();
    Ok(Current { health, latest })
}

/// The charts of `range` ending at `now`, read from the rollups only.
async fn read_charts(
    store: &Store,
    id: &MonitorId,
    range: Range,
    now: Timestamp,
) -> valycheck_store::Result<Charts> {
    let buckets = store.rollups(id, range.chart_range(), now).await?;
    Ok(Charts { range, bars: bars(&buckets, range, now) })
}

/// The bars of `range` at `now`, gaps filled.
fn bars(buckets: &[valycheck_store::Bucket], range: Range, now: Timestamp) -> Vec<Bucket> {
    list::spans(buckets, now, range.bar_seconds(), range.bars())
}

/// Page `page` (from 1) of the latest beats, newest first.
async fn read_beats(
    store: &Store,
    id: &MonitorId,
    page: u32,
) -> valycheck_store::Result<BeatsPage> {
    let page = page.clamp(1, MAX_PAGE);
    let shown = page.saturating_mul(PAGE_SIZE);
    let skip = usize::try_from(shown.saturating_sub(PAGE_SIZE)).unwrap_or(usize::MAX);
    let beats = store.latest_beats(id, shown.saturating_add(1)).await?;
    let older = beats.len() > usize::try_from(shown).unwrap_or(usize::MAX) && page < MAX_PAGE;
    let beats: Vec<Beat> = beats
        .into_iter()
        .skip(skip)
        .take(usize::try_from(PAGE_SIZE).unwrap_or(usize::MAX))
        .collect();
    Ok(BeatsPage { beats, page, older })
}

/// The events the detail page of `id` gets for `event`: its status
/// afresh for a beat or a new state, and the beat as a new row of the
/// table. Events about other monitors, and transitions, send nothing.
pub(crate) async fn live(store: &Store, id: &MonitorId, event: &Event) -> Vec<SseEvent> {
    if event.monitor() != id {
        return Vec::new();
    }
    let result = async {
        let current = match event {
            Event::Beat(beat) => Current { health: Some(beat.health), latest: Some(beat.clone()) },
            Event::State { health, .. } => {
                Current { health: Some(*health), ..current(store, id).await? }
            }
            Event::Transition { .. } => return Ok(Vec::new()),
        };
        let Some(monitor) = store.monitor(id).await? else { return Ok(Vec::new()) };
        let mut events = vec![status_event(&monitor, &current)];
        if let Event::Beat(beat) = event {
            let row = monitor_detail::beat_row(beat).into_string();
            events.push(SseEvent::default().event(BEAT_EVENT).data(row));
        }
        Ok::<_, valycheck_store::Error>(events)
    };
    match result.await {
        Ok(events) => events,
        Err(e) => {
            tracing::warn!(monitor = %id, error = %e, "cannot render a live detail update");
            Vec::new()
        }
    }
}

/// The detail page's status as stored, for a subscriber that lagged. Beats
/// it missed are not added to the table; a reload shows them.
pub(crate) async fn live_snapshot(store: &Store, id: &MonitorId) -> Vec<SseEvent> {
    let result = async {
        let Some(monitor) = store.monitor(id).await? else { return Ok(Vec::new()) };
        let current = current(store, id).await?;
        Ok::<_, valycheck_store::Error>(vec![status_event(&monitor, &current)])
    };
    match result.await {
        Ok(events) => events,
        Err(e) => {
            tracing::warn!(monitor = %id, error = %e, "cannot render the detail snapshot");
            Vec::new()
        }
    }
}

fn status_event(monitor: &Monitor, current: &Current) -> SseEvent {
    let status = monitor_detail::status(monitor, current, Timestamp::now()).into_string();
    SseEvent::default().event(STATUS_EVENT).data(status)
}

#[cfg(test)]
mod tests;
