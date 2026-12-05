//! Static files embedded in the binary: the stylesheets, the theme script,
//! the vendored Basecoat CSS, htmx and its SSE extension.
//!
//! Pages link to [`url`], which carries a content hash in its query (`?v=…`).
//! A request whose `v` matches the embedded file is cached for a year as
//! immutable; any other request (no `v`, or one from an older build) must be
//! revalidated, which the `ETag` turns into a cheap `304 Not Modified`.

use axum::extract::Path;
use axum::http::{HeaderMap, HeaderValue, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use data_encoding::HEXLOWER;
use rust_embed::{Embed, EmbeddedFile};

use crate::views;

/// valycheck's stylesheet, every page's last: its theme and layout.
pub const STYLESHEET: &str = "app.css";
/// The script that applies the theme before the page paints (see
/// `assets/README.md`).
pub const THEME_JS: &str = "theme.js";
/// The vendored htmx release (see `assets/README.md`).
pub const HTMX: &str = "htmx.min.js";
/// The vendored htmx SSE extension (see `assets/README.md`).
pub const HTMX_SSE: &str = "htmx-ext-sse.min.js";
/// The vendored Basecoat CSS, the component styles every page loads before
/// [`STYLESHEET`] (see `assets/README.md`).
pub const BASECOAT_CSS: &str = "basecoat.cdn.min.css";

/// The stylesheets every page links, in cascade order.
pub const STYLESHEETS: [&str; 2] = [BASECOAT_CSS, STYLESHEET];

/// `Cache-Control` for a request that names the current version.
const IMMUTABLE: &str = "public, max-age=31536000, immutable";
/// `Cache-Control` for any other request: cache, but revalidate every time.
const REVALIDATE: &str = "no-cache";

#[derive(Embed, Debug)]
#[folder = "assets/"]
struct Assets;

/// The kinds of file served from `/assets`. Anything else is not found, so files
/// kept beside the assets (the README) are never served.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Css,
    Js,
}

impl Kind {
    fn of(path: &str) -> Option<Self> {
        match path.rsplit_once('.')?.1 {
            "css" => Some(Self::Css),
            "js" => Some(Self::Js),
            _ => None,
        }
    }

    const fn content_type(self) -> &'static str {
        match self {
            Self::Css => "text/css; charset=utf-8",
            Self::Js => "text/javascript; charset=utf-8",
        }
    }
}

/// The URL of the embedded asset `name`, versioned by its content hash.
pub fn url(name: &str) -> String {
    match Assets::get(name) {
        Some(file) => format!("/assets/{name}?v={}", version(&file)),
        None => format!("/assets/{name}"),
    }
}

/// The first 8 bytes of the file's sha256, as hex: short, and enough to tell
/// two builds' copies apart.
fn version(file: &EmbeddedFile) -> String {
    HEXLOWER.encode(file.metadata.sha256_hash().get(..8).unwrap_or_default())
}

/// Whether an `If-None-Match` header matches `etag` (weak comparison, as for
/// a `GET`).
fn matches(if_none_match: &HeaderValue, etag: &str) -> bool {
    let Ok(value) = if_none_match.to_str() else {
        return false;
    };
    value
        .split(',')
        .map(|tag| tag.trim().trim_start_matches("W/"))
        .any(|tag| tag == "*" || tag == etag)
}

/// `GET /assets/{*path}`: an embedded file with its content type, cache headers
/// and `ETag`, or `304` when the client's copy is current.
pub async fn serve(Path(path): Path<String>, uri: Uri, headers: HeaderMap) -> Response {
    let (Some(kind), Some(file)) = (Kind::of(&path), Assets::get(&path)) else {
        return views::not_found().await.into_response();
    };
    let etag = format!("\"{}\"", HEXLOWER.encode(&file.metadata.sha256_hash()));
    let current = uri.query() == Some(format!("v={}", version(&file)).as_str());
    let cache = if current { IMMUTABLE } else { REVALIDATE };
    let not_modified =
        headers.get(header::IF_NONE_MATCH).is_some_and(|value| matches(value, &etag));
    let common = [(header::ETAG, etag), (header::CACHE_CONTROL, cache.to_owned())];
    if not_modified {
        return (StatusCode::NOT_MODIFIED, common).into_response();
    }
    (common, [(header::CONTENT_TYPE, kind.content_type())], file.data).into_response()
}

#[cfg(test)]
mod tests {
    use axum::body::{Body, to_bytes};
    use axum::http::{Request, StatusCode, header};
    use axum::response::Response;
    use tower::ServiceExt;

    use super::{Assets, BASECOAT_CSS, HEXLOWER, HTMX, HTMX_SSE, STYLESHEET, THEME_JS, url};
    use crate::router;
    use crate::test_support::state;

    /// The embedded sha256 recorded in `assets/README.md` for the vendored htmx
    /// 2.0.11: the upstream file plus the final newline the EOF gate requires.
    const HTMX_SHA256: &str = "7f14135fe8ee3ed5f1a85fea21ba4dfba8236d697c4f95ab575d1c9091bb06ca";
    /// The embedded sha256 recorded in `assets/README.md` for the vendored htmx
    /// SSE extension 2.2.4, again with a final newline.
    const HTMX_SSE_SHA256: &str =
        "cd2a733fbe906a4d4f905cc1d8040d0a06504a6ee005bbcfafea8aac157e48fe";
    /// The embedded sha256 recorded in `assets/README.md` for the vendored
    /// Basecoat CSS 1.3.0, which needed no change.
    const BASECOAT_CSS_SHA256: &str =
        "f149b0b6a4357b1b7fd8be4cafe1116d7bb92795195e6cd529d79f6a86cb8d9d";

    async fn get(uri: &str, if_none_match: Option<&str>) -> Response {
        let mut request = Request::get(uri);
        if let Some(etag) = if_none_match {
            request = request.header(header::IF_NONE_MATCH, etag);
        }
        let request = request.body(Body::empty()).unwrap();
        let (state, _dir) = state().await;
        router(state).oneshot(request).await.unwrap()
    }

    fn header_of(response: &Response, name: header::HeaderName) -> &str {
        response.headers().get(name).unwrap().to_str().unwrap()
    }

    #[test]
    fn vendored_htmx_matches_the_pinned_checksum() {
        let file = Assets::get(HTMX).unwrap();
        assert_eq!(HEXLOWER.encode(&file.metadata.sha256_hash()), HTMX_SHA256);
    }

    #[test]
    fn vendored_htmx_sse_matches_the_pinned_checksum() {
        let file = Assets::get(HTMX_SSE).unwrap();
        assert_eq!(HEXLOWER.encode(&file.metadata.sha256_hash()), HTMX_SSE_SHA256);
    }

    #[test]
    fn vendored_basecoat_matches_the_pinned_checksum() {
        let file = Assets::get(BASECOAT_CSS).unwrap();
        assert_eq!(HEXLOWER.encode(&file.metadata.sha256_hash()), BASECOAT_CSS_SHA256);
    }

    #[tokio::test]
    async fn assets_are_served_with_their_content_type() {
        for (name, content_type) in [
            (BASECOAT_CSS, "text/css; charset=utf-8"),
            (STYLESHEET, "text/css; charset=utf-8"),
            (THEME_JS, "text/javascript; charset=utf-8"),
            (HTMX, "text/javascript; charset=utf-8"),
            (HTMX_SSE, "text/javascript; charset=utf-8"),
        ] {
            let response = get(&format!("/assets/{name}"), None).await;
            assert_eq!(response.status(), StatusCode::OK, "{name}");
            assert_eq!(header_of(&response, header::CONTENT_TYPE), content_type);
            let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
            assert_eq!(body.as_ref(), Assets::get(name).unwrap().data.as_ref());
        }
    }

    #[tokio::test]
    async fn versioned_url_is_immutable() {
        let response = get(&url(HTMX), None).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            header_of(&response, header::CACHE_CONTROL),
            "public, max-age=31536000, immutable"
        );
    }

    #[tokio::test]
    async fn unversioned_or_stale_url_must_revalidate() {
        for uri in ["/assets/app.css", "/assets/app.css?v=0000000000000000"] {
            let response = get(uri, None).await;
            assert_eq!(response.status(), StatusCode::OK, "{uri}");
            assert_eq!(header_of(&response, header::CACHE_CONTROL), "no-cache", "{uri}");
        }
    }

    #[tokio::test]
    async fn matching_etag_is_not_modified() {
        let first = get("/assets/app.css", None).await;
        let etag = header_of(&first, header::ETAG).to_owned();
        assert!(etag.starts_with('"') && etag.ends_with('"'), "{etag}");

        let again = get("/assets/app.css", Some(&etag)).await;
        assert_eq!(again.status(), StatusCode::NOT_MODIFIED);
        assert_eq!(header_of(&again, header::ETAG), etag);
        let body = to_bytes(again.into_body(), usize::MAX).await.unwrap();
        assert!(body.is_empty());

        let weak = get("/assets/app.css", Some(&format!("\"other\", W/{etag}"))).await;
        assert_eq!(weak.status(), StatusCode::NOT_MODIFIED);

        let stale = get("/assets/app.css", Some("\"other\"")).await;
        assert_eq!(stale.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn other_files_are_not_found() {
        for uri in ["/assets/README.md", "/assets/missing.css", "/assets/../Cargo.toml"] {
            assert_eq!(get(uri, None).await.status(), StatusCode::NOT_FOUND, "{uri}");
        }
    }
}
