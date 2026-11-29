//! Public status pages: `GET /status/{slug}`, open to anyone.
//!
//! Each [`StatusPage`] is declared in `valycheck.toml` and picks monitors
//! by label matchers (notify's [`Matcher`], the same syntax routes use). A
//! page shows only what [`views::status::Entry`] carries: a monitor's name,
//! its health, its 24-hour uptime and its hourly uptime bars. Ids, labels,
//! check targets and latencies never reach the page.

use std::fmt;
use std::str::FromStr;

use axum::Router;
use axum::extract::{Path, State};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use jiff::Timestamp;
use serde::Deserialize;
use valycheck_core::{Labels, RESERVED_LABELS};
use valycheck_notify::Matcher;
use valycheck_store::Store;

use crate::AppState;
use crate::list::{self, Status};
use crate::views::{self, status::Entry};

/// The longest slug, in characters.
const MAX_SLUG_CHARS: usize = 64;

/// The status page routes.
pub(crate) fn routes() -> Router<AppState> {
    Router::new().route("/status/{slug}", get(status_page))
}

/// One public status page, as `[[status_page]]` declares it.
///
/// A page with no matchers shows every monitor, as a route with none
/// matches every alert.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct StatusPage {
    /// Where the page is: `/status/<slug>`.
    pub slug: Slug,
    /// The page's heading and title.
    pub title: String,
    /// A paragraph under the heading.
    #[serde(default)]
    pub description: Option<String>,
    /// Which monitors the page shows: those whose labels satisfy all of these.
    #[serde(default)]
    pub matchers: Vec<Matcher>,
}

impl StatusPage {
    /// Whether a monitor with `labels` is on this page.
    #[must_use]
    pub fn selects(&self, labels: &Labels) -> bool {
        self.matchers.iter().all(|matcher| matcher.matches(labels))
    }

    /// Checks the rules serde cannot: a title that is not blank, and no
    /// matcher on a reserved label, which monitors never carry and so would
    /// silently match nothing (or everything).
    ///
    /// # Errors
    ///
    /// Says which rule the page breaks.
    pub fn check(&self) -> Result<(), String> {
        if self.title.trim().is_empty() {
            return Err("the title is empty".to_owned());
        }
        if let Some(matcher) =
            self.matchers.iter().find(|m| RESERVED_LABELS.contains(&m.name.as_str()))
        {
            return Err(format!(
                "matcher `{matcher}`: `{}` is not a monitor label; status pages match monitor labels only",
                matcher.name
            ));
        }
        Ok(())
    }
}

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
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let valid = !s.is_empty()
            && s.chars().count() <= MAX_SLUG_CHARS
            && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
            && !s.starts_with('-')
            && !s.ends_with('-');
        if valid {
            Ok(Self(s.to_owned()))
        } else {
            Err(format!(
                "invalid slug `{s}`: use 1 to {MAX_SLUG_CHARS} lowercase letters, digits and `-`, \
                 not starting or ending with `-`"
            ))
        }
    }
}

impl TryFrom<String> for Slug {
    type Error = String;

    fn try_from(s: String) -> Result<Self, Self::Error> {
        s.parse()
    }
}

impl fmt::Display for Slug {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// `GET /status/{slug}`: the page, or a public `404`.
async fn status_page(State(state): State<AppState>, Path(slug): Path<String>) -> Response {
    let Some(page) = state.status_pages.iter().find(|page| page.slug.as_str() == slug) else {
        return views::status::not_found().into_response();
    };
    match entries(&state.store, page, Timestamp::now()).await {
        Ok(entries) => views::status::page(page, &entries).into_response(),
        Err(e) => {
            tracing::error!("cannot render status page {slug}: {e}");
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
    let mut entries = Vec::new();
    for monitor in store.monitors().await? {
        if !page.selects(&monitor.labels) {
            continue;
        }
        let status = Status::stored(store, &monitor.id).await?;
        let row = list::row(store, &monitor, status, now).await?;
        entries.push(Entry::from(row));
    }
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use axum::body::{Body, to_bytes};
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;
    use valycheck_core::{Check, HttpCheck};

    use super::*;
    use crate::router;
    use crate::test_support::{monitor, state};

    fn page(toml: &str) -> StatusPage {
        toml::from_str(toml).unwrap()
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
            assert!(bad.parse::<Slug>().is_err(), "{bad:?} accepted");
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
        assert_eq!(page.description, None);
        let labels = |pairs: &[(&str, &str)]| -> Labels {
            pairs.iter().map(|&(k, v)| (k.to_owned(), v.to_owned())).collect()
        };
        assert!(page.selects(&labels(&[("env", "prod")])));
        assert!(page.selects(&labels(&[("env", "prod"), ("team", "core")])));
        assert!(!page.selects(&labels(&[("env", "prod"), ("team", "infra")])));
        assert!(!page.selects(&labels(&[])));
        assert!(page.check().is_ok());
    }

    #[test]
    fn check_rejects_blank_titles_and_reserved_labels() {
        let blank = page("slug = \"a\"\ntitle = \" \"");
        assert!(blank.check().unwrap_err().contains("title"));
        let reserved = page("slug = \"a\"\ntitle = \"A\"\nmatchers = [\"monitor = api\"]");
        assert!(reserved.check().unwrap_err().contains("not a monitor label"));
        assert!(toml::from_str::<StatusPage>("slug = \"a\"\ntitle = \"A\"\nurl = \"x\"").is_err());
    }

    #[tokio::test]
    async fn only_selected_monitors_are_shown_without_a_login() {
        let (state, _dir) = state().await;
        let store = state.store.clone();
        let mut api = monitor("public-api");
        api.labels = Labels::from([("env".to_owned(), "prod".to_owned())]);
        api.check = Check::Http(
            toml::from_str::<HttpCheck>(r#"url = "https://secret.internal.example/health""#)
                .unwrap(),
        );
        let mut db = monitor("staging-database");
        db.labels = Labels::from([("env".to_owned(), "staging".to_owned())]);
        let unlabelled = monitor("hidden-host");
        for m in [&api, &db, &unlabelled] {
            store.insert_monitor(m).await.unwrap();
        }
        let prod = page(
            r#"slug = "prod"
title = "Production"
matchers = ["env = prod"]"#,
        );
        let app = router(state.with_status_pages(vec![prod]));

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
}
