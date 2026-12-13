//! Public status pages: `GET /status/{slug}`, open to anyone.
//!
//! Each [`StatusPage`] is declared in `valycheck.toml` and picks monitors
//! by label matchers (notify's [`Matcher`], the same syntax routes use). A
//! page shows only what [`views::status::Entry`] carries: a monitor's name,
//! its health, its 24-hour uptime and its hourly uptime bars. Ids, labels,
//! check targets and latencies never reach the page.
//!
//! The pages are whatever [`AppState`] holds, and a config reload replaces
//! them after the server has started: a page left out answers the `404`, and
//! one that changed shows its new title and selects by its new matchers.

use std::collections::{BTreeSet, HashMap};
use std::fmt;
use std::future::Future;
use std::str::FromStr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::Router;
use axum::extract::{Path, State};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use jiff::Timestamp;
use serde::Deserialize;
use serde::de::{self, Deserializer};
use valycheck_core::{Labels, RESERVED_LABELS};
use valycheck_notify::Matcher;
use valycheck_store::Store;

use crate::AppState;
use crate::list::{self, Status};
use crate::views::{self, status::Entry};

/// The longest slug, in characters.
const MAX_SLUG_CHARS: usize = 64;

/// How long a status page's entries are served from memory before the store
/// is read again. The page is public, so this bounds the queries anonymous
/// clients can cause to one read per page per period: requests that find a
/// page's entries stale while another request is reading them wait for that
/// read and are served its result (see [`EntriesCache`]).
const ENTRIES_TTL: Duration = Duration::from_secs(10);

/// The status page routes.
pub(crate) fn routes() -> Router<AppState> {
    Router::new().route("/status/{slug}", get(status_page))
}

/// One public status page, as `[[status_page]]` declares it.
///
/// A page with no matchers shows every monitor, as a route with none
/// matches every alert.
///
/// Its title is never blank and no matcher is on a reserved label: both
/// [`StatusPage::new`] and deserializing refuse such a page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusPage {
    slug: Slug,
    title: String,
    description: Option<String>,
    matchers: Vec<Matcher>,
}

/// A `[[status_page]]` table as written, before [`StatusPage::new`]
/// checks it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StatusPageDef {
    slug: Slug,
    title: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    matchers: Vec<Matcher>,
}

impl<'de> Deserialize<'de> for StatusPage {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let StatusPageDef { slug, title, description, matchers } =
            StatusPageDef::deserialize(deserializer)?;
        let named = slug.clone();
        Self::new(slug, title, description, matchers)
            .map_err(|e| de::Error::custom(format_args!("status page `{named}`: {e}")))
    }
}

impl StatusPage {
    /// The page at `/status/<slug>`, headed `title` with `description`
    /// under it, showing the monitors whose labels satisfy all of
    /// `matchers`.
    ///
    /// # Errors
    ///
    /// [`InvalidStatusPage::EmptyTitle`] for a blank title, or
    /// [`InvalidStatusPage::ReservedLabel`] with the first matcher on a
    /// reserved label, which monitors never carry and so would silently
    /// match nothing (or everything).
    pub fn new(
        slug: Slug,
        title: String,
        description: Option<String>,
        matchers: Vec<Matcher>,
    ) -> Result<Self, InvalidStatusPage> {
        if title.trim().is_empty() {
            return Err(InvalidStatusPage::EmptyTitle);
        }
        if let Some(matcher) = matchers.iter().find(|m| RESERVED_LABELS.contains(&m.name())) {
            return Err(InvalidStatusPage::ReservedLabel(matcher.clone()));
        }
        Ok(Self { slug, title, description, matchers })
    }

    /// Where the page is: `/status/<slug>`.
    #[must_use]
    pub fn slug(&self) -> &Slug {
        &self.slug
    }

    /// The page's heading and title.
    #[must_use]
    pub fn title(&self) -> &str {
        &self.title
    }

    /// A paragraph under the heading.
    #[must_use]
    pub fn description(&self) -> Option<&str> {
        self.description.as_deref()
    }

    /// Which monitors the page shows: those whose labels satisfy all of these.
    #[must_use]
    pub fn matchers(&self) -> &[Matcher] {
        &self.matchers
    }

    /// Whether a monitor with `labels` is on this page.
    #[must_use]
    pub fn selects(&self, labels: &Labels) -> bool {
        self.matchers.iter().all(|matcher| matcher.matches(labels))
    }
}

/// A rule a [`StatusPage`] breaks, from [`StatusPage::new`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum InvalidStatusPage {
    /// The title is blank.
    EmptyTitle,
    /// The matcher is on a reserved label, which monitors never carry.
    ReservedLabel(Matcher),
}

impl fmt::Display for InvalidStatusPage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyTitle => f.write_str("the title is empty"),
            Self::ReservedLabel(matcher) => write!(
                f,
                "matcher `{matcher}`: `{}` is not a monitor label; status pages match monitor labels only",
                matcher.name()
            ),
        }
    }
}

impl std::error::Error for InvalidStatusPage {}

/// Status pages with unique slugs, in the order given: what
/// [`AppState::with_status_pages`] and [`AppState::set_status_pages`]
/// take, so two pages can never share `/status/<slug>` or its cached
/// entries.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StatusPageSet(Vec<StatusPage>);

impl StatusPageSet {
    /// `pages`, in order.
    ///
    /// # Errors
    ///
    /// [`DuplicateSlug`] with the first slug that two of `pages` share.
    pub fn new(pages: Vec<StatusPage>) -> Result<Self, DuplicateSlug> {
        let mut seen = BTreeSet::new();
        if let Some(page) = pages.iter().find(|page| !seen.insert(page.slug())) {
            return Err(DuplicateSlug(page.slug().clone()));
        }
        Ok(Self(pages))
    }

    /// The pages, in order.
    #[must_use]
    pub fn as_slice(&self) -> &[StatusPage] {
        &self.0
    }

    /// The pages, in order.
    pub fn iter(&self) -> std::slice::Iter<'_, StatusPage> {
        self.0.iter()
    }

    /// The pages, in order.
    #[must_use]
    pub fn into_vec(self) -> Vec<StatusPage> {
        self.0
    }
}

impl<'a> IntoIterator for &'a StatusPageSet {
    type Item = &'a StatusPage;
    type IntoIter = std::slice::Iter<'a, StatusPage>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

/// Two status pages with one slug, from [`StatusPageSet::new`]; holds the
/// slug.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuplicateSlug(Slug);

impl DuplicateSlug {
    /// The slug used more than once.
    #[must_use]
    pub fn slug(&self) -> &Slug {
        &self.0
    }
}

impl fmt::Display for DuplicateSlug {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "status page slug `{}` is used more than once", self.0)
    }
}

impl std::error::Error for DuplicateSlug {}

/// Why a string is not a [`Slug`]; holds the string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidSlug(String);

impl fmt::Display for InvalidSlug {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "invalid slug `{}`: use 1 to {MAX_SLUG_CHARS} lowercase letters, digits and `-`, \
             not starting or ending with `-`",
            self.0
        )
    }
}

impl std::error::Error for InvalidSlug {}

/// A status page's address: 1 to 64 lowercase ASCII letters, digits and
/// `-`, neither starting nor ending with `-`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
#[serde(try_from = "String")]
pub struct Slug(String);

impl Slug {
    /// The slug as written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for Slug {
    type Err = InvalidSlug;

    /// # Errors
    ///
    /// [`InvalidSlug`] when `s` breaks the rules [`Slug`] names.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let valid = !s.is_empty()
            && s.chars().count() <= MAX_SLUG_CHARS
            && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
            && !s.starts_with('-')
            && !s.ends_with('-');
        if valid { Ok(Self(s.to_owned())) } else { Err(InvalidSlug(s.to_owned())) }
    }
}

impl TryFrom<String> for Slug {
    type Error = InvalidSlug;

    fn try_from(s: String) -> Result<Self, Self::Error> {
        s.parse()
    }
}

impl fmt::Display for Slug {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The status pages, and their entries as last read from the store.
///
/// [`AppState::set_status_pages`] replaces both together: a new set of pages
/// starts with an empty cache, so no entry selected by an old page's
/// matchers outlives that page.
#[derive(Debug, Clone, Default)]
pub(crate) struct StatusPages {
    /// The pages, in the order the config lists them.
    pub pages: Arc<[StatusPage]>,
    /// Their entries as last read.
    pub cache: Arc<EntriesCache>,
}

/// Each status page's entries as last read from the store, and when.
///
/// Keyed by slug, and only configured pages' slugs reach it, so it holds at
/// most one entry per `[[status_page]]`. An entry is served for
/// [`ENTRIES_TTL`], then read again; nothing else invalidates it, but the
/// cache itself is dropped with its pages (see [`StatusPages`]). Each page
/// has its own async lock, held across the read, so concurrent misses on one
/// page cause one store read and the others are served its result.
#[derive(Debug, Default)]
pub(crate) struct EntriesCache(Mutex<HashMap<Slug, Slot>>);

/// A page's entries and when they were read, behind the lock a read holds.
type Slot = Arc<tokio::sync::Mutex<Option<Cached>>>;

/// A page's entries and when they were read.
type Cached = (Instant, Arc<[Entry]>);

impl EntriesCache {
    /// `slug`'s slot, made empty on first use.
    fn slot(&self, slug: &Slug) -> Slot {
        #[expect(clippy::expect_used, reason = "a poisoned cache must not serve a public page")]
        let mut slots = self.0.lock().expect("status page cache mutex poisoned");
        Arc::clone(slots.entry(slug.clone()).or_default())
    }

    /// `slug`'s entries: those kept if they were read less than
    /// [`ENTRIES_TTL`] before `now()`, else the result of `read`, kept as
    /// read at `now()` once it completes. `now()` is asked after the lock is
    /// held, so a caller that waited out another's read is served its result. Concurrent calls for one slug run `read` once; the others
    /// wait for it. A failed read keeps nothing, so the next caller reads.
    async fn get_or_read<E, F>(
        &self,
        slug: &Slug,
        now: impl Fn() -> Instant,
        read: impl FnOnce() -> F,
    ) -> Result<Arc<[Entry]>, E>
    where
        F: Future<Output = Result<Vec<Entry>, E>>,
    {
        let slot = self.slot(slug);
        let mut cached = slot.lock().await;
        if let Some((read_at, entries)) = cached.as_ref()
            && now().saturating_duration_since(*read_at) < ENTRIES_TTL
        {
            return Ok(Arc::clone(entries));
        }
        let entries: Arc<[Entry]> = read().await?.into();
        *cached = Some((now(), Arc::clone(&entries)));
        drop(cached);
        Ok(entries)
    }
}

/// `GET /status/{slug}`: the page, or a public `404`. Its entries are read
/// at most once per [`ENTRIES_TTL`].
async fn status_page(State(state): State<AppState>, Path(slug): Path<String>) -> Response {
    let status_pages = state.status_pages.get();
    let Some(page) = status_pages.pages.iter().find(|page| page.slug().as_str() == slug) else {
        return views::status::not_found().into_response();
    };
    let read = || entries(&state.store, page, Timestamp::now());
    match status_pages.cache.get_or_read(page.slug(), Instant::now, read).await {
        Ok(entries) => views::status::page(page, &entries).into_response(),
        Err(e) => {
            tracing::error!(slug = %page.slug(), error = %e, "cannot render a status page");
            views::status::unavailable().into_response()
        }
    }
}

/// The monitors `page` selects, as stored at `now`, by name.
async fn entries(
    store: &Store,
    page: &StatusPage,
    now: Timestamp,
) -> valycheck_store::Result<Vec<Entry>> {
    let selected = store.monitors().await?.into_iter().filter(|m| page.selects(m.labels()));
    let mut entries = list::per_monitor(selected, |monitor| async move {
        let status = Status::stored(store, &monitor.id).await?;
        list::row(store, &monitor, status, now).await.map(Entry::from)
    })
    .await?;
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use axum::body::{Body, to_bytes};
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;
    use valycheck_core::{Check, HttpCheck, Monitor};

    use super::*;
    use crate::router;
    use crate::test_support::{monitor, state};

    fn page(toml: &str) -> StatusPage {
        toml::from_str(toml).unwrap()
    }

    fn pages(pages: Vec<StatusPage>) -> StatusPageSet {
        StatusPageSet::new(pages).unwrap()
    }

    async fn get(app: axum::Router, uri: &str) -> (StatusCode, String) {
        let response = app.oneshot(Request::get(uri).body(Body::empty()).unwrap()).await.unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, String::from_utf8(body.to_vec()).unwrap())
    }

    #[test]
    fn slugs_are_lowercase_words() {
        for good in ["prod", "a", "team-core-2"] {
            assert_eq!(good.parse::<Slug>().unwrap().as_str(), good);
        }
        let long = "a".repeat(65);
        for bad in ["", "Prod", "a b", "-a", "a-", "a/b", "é", long.as_str()] {
            let error = bad.parse::<Slug>().unwrap_err();
            assert_eq!(error, InvalidSlug(bad.to_owned()));
            assert!(error.to_string().starts_with("invalid slug"), "{error}");
        }
    }

    #[test]
    fn pages_parse_and_select_by_all_matchers() {
        let page = page(
            r#"
            slug = "prod"
            title = "Production"
            matchers = ["env = prod", "team != infra"]
            "#,
        );
        assert_eq!(page.description(), None);
        let labels = |pairs: &[(&str, &str)]| -> Labels {
            pairs.iter().map(|&(k, v)| (k.to_owned(), v.to_owned())).collect()
        };
        assert!(page.selects(&labels(&[("env", "prod")])));
        assert!(page.selects(&labels(&[("env", "prod"), ("team", "core")])));
        assert!(!page.selects(&labels(&[("env", "prod"), ("team", "infra")])));
        assert!(!page.selects(&labels(&[])));
    }

    #[test]
    fn pages_with_a_blank_title_or_a_reserved_label_cannot_be_built() {
        let slug = || "a".parse::<Slug>().unwrap();
        let blank = StatusPage::new(slug(), " ".to_owned(), None, Vec::new());
        assert_eq!(blank, Err(InvalidStatusPage::EmptyTitle));
        assert_eq!(InvalidStatusPage::EmptyTitle.to_string(), "the title is empty");
        let matcher: Matcher = "monitor = api".parse().unwrap();
        let error = StatusPage::new(slug(), "A".to_owned(), None, vec![matcher]).unwrap_err();
        assert!(matches!(&error, InvalidStatusPage::ReservedLabel(m) if m.name() == "monitor"));
        assert!(error.to_string().contains("not a monitor label"), "{error}");

        // Deserializing goes through the same rules, with the same messages.
        let blank = toml::from_str::<StatusPage>("slug = \"a\"\ntitle = \" \"").unwrap_err();
        assert!(blank.to_string().contains("status page `a`: the title is empty"), "{blank}");
        let reserved = "slug = \"a\"\ntitle = \"A\"\nmatchers = [\"monitor = api\"]";
        let reserved = toml::from_str::<StatusPage>(reserved).unwrap_err().to_string();
        assert!(reserved.contains(&format!("status page `a`: {error}")), "{reserved}");
        assert!(toml::from_str::<StatusPage>("slug = \"a\"\ntitle = \"A\"\nurl = \"x\"").is_err());
    }

    #[test]
    fn a_set_of_pages_refuses_a_repeated_slug() {
        let a = page("slug = \"a\"\ntitle = \"A\"");
        let b = page("slug = \"b\"\ntitle = \"B\"");
        let other_a = page("slug = \"a\"\ntitle = \"Another A\"");
        let set = pages(vec![a.clone(), b.clone()]);
        assert_eq!(set.as_slice(), [a.clone(), b.clone()]);

        let error = StatusPageSet::new(vec![a, b, other_a]).unwrap_err();
        assert_eq!(error.slug().as_str(), "a");
        assert_eq!(error.to_string(), "status page slug `a` is used more than once");
    }

    #[tokio::test]
    async fn only_selected_monitors_are_shown_without_a_login() {
        let (state, _dir) = state().await;
        let store = state.store.clone();
        let mut api = monitor("public-api").into_parts();
        api.labels = Labels::from([("env".to_owned(), "prod".to_owned())]);
        let mut api = Monitor::new(api).unwrap();
        api.check = Check::Http(
            toml::from_str::<HttpCheck>(r#"url = "https://secret.internal.example/health""#)
                .unwrap(),
        );
        let mut db = monitor("staging-database").into_parts();
        db.labels = Labels::from([("env".to_owned(), "staging".to_owned())]);
        let db = Monitor::new(db).unwrap();
        let unlabelled = monitor("hidden-host");
        for m in [&api, &db, &unlabelled] {
            store.insert_monitor(m).await.unwrap();
        }
        let prod = page(
            r#"slug = "prod"
title = "Production"
matchers = ["env = prod"]"#,
        );
        let app = router(state.with_status_pages(pages(vec![prod])));

        let (status, html) = get(app.clone(), "/status/prod").await;
        assert_eq!(status, StatusCode::OK, "{html}");
        assert!(html.contains("<h1>Production</h1>"), "{html}");
        assert!(html.contains("public-api"), "{html}");
        for leak in ["staging-database", "hidden-host", "secret.internal", "127.0.0.1", "env="] {
            assert!(!html.contains(leak), "{leak} leaked: {html}");
        }
        assert!(!html.contains("logout"), "no admin chrome: {html}");

        let (status, html) = get(app, "/status/nope").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert!(!html.contains("logout"), "{html}");
    }

    #[tokio::test]
    async fn a_page_is_read_from_the_store_once_per_ttl() {
        let (state, _dir) = state().await;
        let store = state.store.clone();
        store.insert_monitor(&monitor("first")).await.unwrap();
        let app =
            router(state.with_status_pages(pages(vec![page("slug = \"all\"\ntitle = \"All\"")])));
        let (_, html) = get(app.clone(), "/status/all").await;
        assert!(html.contains("first"), "{html}");

        // Within the TTL the page is served as first read.
        store.insert_monitor(&monitor("second")).await.unwrap();
        let (status, html) = get(app, "/status/all").await;
        assert_eq!(status, StatusCode::OK);
        assert!(html.contains("first") && !html.contains("second"), "{html}");
    }

    #[tokio::test]
    async fn replaced_pages_drop_the_cached_entries_of_the_pages_they_replace() {
        let (state, _dir) = state().await;
        let store = state.store.clone();
        let mut old_pick = monitor("old-pick").into_parts();
        old_pick.labels = Labels::from([("env".to_owned(), "prod".to_owned())]);
        store.insert_monitor(&Monitor::new(old_pick).unwrap()).await.unwrap();
        let mut new_pick = monitor("new-pick").into_parts();
        new_pick.labels = Labels::from([("env".to_owned(), "staging".to_owned())]);
        store.insert_monitor(&Monitor::new(new_pick).unwrap()).await.unwrap();
        let state = state.with_status_pages(pages(vec![page(
            "slug = \"all\"\ntitle = \"Old\"\nmatchers = [\"env = prod\"]",
        )]));
        let app = router(state.clone());
        let (status, html) = get(app.clone(), "/status/all").await;
        assert_eq!(status, StatusCode::OK);
        assert!(html.contains("old-pick") && !html.contains("new-pick"), "{html}");

        // The same slug, now selecting other monitors: within the TTL of the
        // first read, nothing the old page selected is served.
        let changed = page(
            r#"slug = "all"
title = "Production"
matchers = ["env = staging"]"#,
        );
        state.set_status_pages(pages(vec![changed]));
        let (status, html) = get(app, "/status/all").await;
        assert_eq!(status, StatusCode::OK, "{html}");
        assert!(html.contains("<h1>Production</h1>"), "{html}");
        assert!(html.contains("new-pick") && !html.contains("old-pick"), "{html}");
    }

    /// Reads `cache`'s `slug` at `now`, counting store reads in `reads`.
    async fn read_counting(
        cache: &EntriesCache,
        slug: &Slug,
        now: Instant,
        reads: &AtomicUsize,
    ) -> Arc<[Entry]> {
        let read = || async {
            reads.fetch_add(1, Ordering::SeqCst);
            // Suspend mid-read, so concurrent callers find it in flight.
            tokio::task::yield_now().await;
            Ok::<_, std::convert::Infallible>(Vec::new())
        };
        let Ok(entries) = cache.get_or_read(slug, || now, read).await;
        entries
    }

    #[tokio::test]
    async fn cached_entries_expire_after_the_ttl() {
        let cache = EntriesCache::default();
        let reads = AtomicUsize::new(0);
        let slug: Slug = "a".parse().unwrap();
        let read_at = Instant::now();
        read_counting(&cache, &slug, read_at, &reads).await;
        assert_eq!(reads.load(Ordering::SeqCst), 1);
        read_counting(&cache, &slug, read_at, &reads).await;
        let almost = ENTRIES_TTL.checked_sub(Duration::from_millis(1)).unwrap();
        read_counting(&cache, &slug, read_at.checked_add(almost).unwrap(), &reads).await;
        assert_eq!(reads.load(Ordering::SeqCst), 1, "fresh within the TTL");
        read_counting(&cache, &slug, read_at.checked_add(ENTRIES_TTL).unwrap(), &reads).await;
        assert_eq!(reads.load(Ordering::SeqCst), 2, "read again at the TTL");
        read_counting(&cache, &"b".parse().unwrap(), read_at, &reads).await;
        assert_eq!(reads.load(Ordering::SeqCst), 3, "pages are cached apart");
    }

    #[tokio::test]
    async fn concurrent_misses_on_an_expired_page_read_the_store_once() {
        let cache = EntriesCache::default();
        let reads = AtomicUsize::new(0);
        let slug: Slug = "a".parse().unwrap();
        let read_at = Instant::now();
        let first = read_counting(&cache, &slug, read_at, &reads).await;
        let expired = read_at.checked_add(ENTRIES_TTL).unwrap();
        let served = futures_util::future::join_all(
            (0..8).map(|_| read_counting(&cache, &slug, expired, &reads)),
        )
        .await;
        assert_eq!(reads.load(Ordering::SeqCst), 2, "one read for the eight misses");
        assert!(served.iter().all(|entries| Arc::ptr_eq(entries, &served[0])));
        assert!(!Arc::ptr_eq(&served[0], &first), "the expired entries were replaced");
    }

    #[tokio::test]
    async fn a_failed_read_keeps_nothing() {
        let cache = EntriesCache::default();
        let slug: Slug = "a".parse().unwrap();
        let now = Instant::now();
        let failed =
            cache.get_or_read(&slug, || now, || async { Err::<Vec<Entry>, _>("down") }).await;
        assert_eq!(failed.err(), Some("down"));
        let reads = AtomicUsize::new(0);
        read_counting(&cache, &slug, now, &reads).await;
        assert_eq!(reads.load(Ordering::SeqCst), 1, "the next caller reads");
    }
}
