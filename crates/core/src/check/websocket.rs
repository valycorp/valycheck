use std::{collections::BTreeMap, fmt};

use serde::{Deserialize, Serialize};

use super::{
    TlsPolicy, default_timeout, header_rules, redact::header_names, redact_url, url_host,
    url_scheme,
};
use crate::{Interval, RuleError};

/// A WebSocket connection to `url`: the upgrade handshake must succeed and,
/// when set, `send` is sent and the first data message that comes back
/// must contain `expect`.
///
/// `url` may carry a token, in its userinfo or a query parameter:
/// [`fmt::Debug`] shows it as [`redact_url`] does, which hides both. Header
/// values often carry one too, so [`fmt::Debug`] shows only their names;
/// and the message sent is often the API's login, so it shows as `***`.
///
/// The URL and headers are set only through [`WebSocketCheck::new`],
/// deserializing included, so the URL is always `ws://` or `wss://` with a
/// host, every header can be sent and none replaces one of
/// [`WebSocketCheck::HANDSHAKE_HEADERS`].
///
/// [`Serialize`] writes the URL, the headers and `send` in clear: that is the form the store keeps, and
/// it is the one use a check's serialization is for (see the decision on
/// [`redact_url`]).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "WebSocketDef", into = "WebSocketDef")]
pub struct WebSocketCheck {
    url: String,
    headers: BTreeMap<String, String>,
    /// A text message to send once connected; nothing when left out.
    pub send: Option<String>,
    /// Text the first data message from the server must contain; no message
    /// is awaited when left out, and `""` accepts any message.
    pub expect: Option<String>,
    /// How long connecting, the handshake and the exchange may take
    /// together; 10 seconds when left out.
    pub timeout: Interval,
    /// Whether to verify a `wss://` server's certificate; verified when left
    /// out.
    pub tls: TlsPolicy,
}

impl WebSocketCheck {
    /// The timeout of a check that does not set one: 10 seconds.
    pub const DEFAULT_TIMEOUT: Interval = super::DEFAULT_TIMEOUT;

    /// The headers the upgrade handshake sets itself, which `headers` may
    /// not replace (compared without case). `Host` and
    /// `Sec-WebSocket-Protocol` may be set.
    pub const HANDSHAKE_HEADERS: [&str; 4] =
        ["Connection", "Upgrade", "Sec-WebSocket-Key", "Sec-WebSocket-Version"];

    /// A check that connects to `url` sending `headers` with the upgrade
    /// request, as the HTTP check sends its own; it sends nothing, awaits no
    /// message and has the default timeout and a verified certificate.
    ///
    /// # Errors
    ///
    /// `url` is not `ws://` or `wss://` or names no host (shown as
    /// [`redact_url`] does), a header name is not an RFC 9110 token, a
    /// header value holds a control character other than tab (the error
    /// names the header, never its value), or a header replaces one of
    /// [`Self::HANDSHAKE_HEADERS`].
    pub fn new(url: String, headers: BTreeMap<String, String>) -> Result<Self, RuleError> {
        url_scheme(&url, &["ws", "wss"])?;
        url_host(&url)?;
        header_rules(&headers)?;
        let reserved = headers
            .keys()
            .find(|name| Self::HANDSHAKE_HEADERS.iter().any(|own| own.eq_ignore_ascii_case(name)));
        if let Some(name) = reserved {
            return Err(RuleError::new(format!(
                "header `{name}` is set by the WebSocket handshake"
            )));
        }
        let (send, expect, timeout, tls) = (None, None, Self::DEFAULT_TIMEOUT, TlsPolicy::Verify);
        Ok(Self { url, headers, send, expect, timeout, tls })
    }

    /// The URL to connect to, `ws://` or `wss://`.
    #[must_use = "reading the URL has no effect on its own"]
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Extra headers sent with the upgrade request; none of
    /// [`Self::HANDSHAKE_HEADERS`].
    #[must_use = "reading the headers has no effect on its own"]
    pub const fn headers(&self) -> &BTreeMap<String, String> {
        &self.headers
    }
}

/// A WebSocket check as written.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WebSocketDef {
    url: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    headers: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    send: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    expect: Option<String>,
    #[serde(default = "default_timeout")]
    timeout: Interval,
    #[serde(default)]
    tls: TlsPolicy,
}

impl TryFrom<WebSocketDef> for WebSocketCheck {
    type Error = RuleError;

    fn try_from(def: WebSocketDef) -> Result<Self, Self::Error> {
        let WebSocketDef { url, headers, send, expect, timeout, tls } = def;
        Ok(Self { send, expect, timeout, tls, ..Self::new(url, headers)? })
    }
}

impl From<WebSocketCheck> for WebSocketDef {
    fn from(check: WebSocketCheck) -> Self {
        let WebSocketCheck { url, headers, send, expect, timeout, tls } = check;
        Self { url, headers, send, expect, timeout, tls }
    }
}

impl fmt::Debug for WebSocketCheck {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { url, headers, send, expect, timeout, tls } = self;
        f.debug_struct("WebSocketCheck")
            .field("url", &redact_url(url))
            .field("headers", &header_names(headers))
            .field("send", &send.as_ref().map(|_| "***"))
            .field("expect", expect)
            .field("timeout", timeout)
            .field("tls", tls)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::check::{Check, parse_check as check, refused_check as refused};

    #[test]
    fn websocket_checks_deserialize_round_trip_and_redact() {
        let Check::WebSocket(ws) = check(r#"websocket = { url = "wss://u:s3cret@h/ws" }"#) else {
            panic!("not websocket");
        };
        assert_eq!((ws.send.as_deref(), ws.expect.as_deref()), (None, None));
        assert_eq!((ws.timeout, ws.tls), (Interval::from_secs(10), TlsPolicy::Verify));
        let shown = format!("{ws:?}");
        assert!(!shown.contains("s3cret") && shown.contains("u:***@h"), "{shown}");

        let full = check(
            r#"websocket = { url = "ws://h/ws", send = "ping", expect = "pong", timeout = "2s", tls = "insecure" }"#,
        );
        assert_eq!(full.kind(), "websocket");
        assert_eq!(check(&toml::to_string(&full).unwrap()), full);
        assert!(toml::from_str::<Check>(r#"websocket = { url = "ws://h", query = "x" }"#).is_err());

        let err = refused(r#"websocket = { url = "https://h/ws" }"#);
        assert!(err.contains("must start with `ws://` or `wss://`"), "{err}");
    }

    #[test]
    fn websocket_tokens_are_hidden_in_debug_and_rule_errors() {
        let ws = check(
            r#"websocket = { url = "wss://TOKEN@h/ws?access_token=s3cret", send = "{\"auth\":\"s3cret\"}" }"#,
        );
        let shown = format!("{ws:?}");
        assert!(!shown.contains("TOKEN") && !shown.contains("s3cret"), "{shown}");
        assert!(shown.contains("wss://***@h/ws?access_token=***"), "{shown}");
        assert!(shown.contains(r#"send: Some("***")"#), "{shown}");
        let err = refused(r#"websocket = { url = "https://TOKEN@h/ws?token=s3cret" }"#);
        assert!(!err.contains("TOKEN") && !err.contains("s3cret"), "{err}");
    }

    #[test]
    fn websocket_headers_round_trip_hide_their_values_and_leave_the_handshake_alone() {
        let with_headers = check(
            r#"websocket = { url = "wss://h/ws", headers = { Authorization = "Bearer s3cret", Host = "h.internal" } }"#,
        );
        let Check::WebSocket(ws) = &with_headers else { panic!("not websocket") };
        assert_eq!(ws.headers().get("Authorization").map(String::as_str), Some("Bearer s3cret"));
        assert_eq!(check(&toml::to_string(&with_headers).unwrap()), with_headers);
        let shown = format!("{ws:?}");
        assert!(!shown.contains("s3cret") && !shown.contains("h.internal"), "{shown}");
        assert!(shown.contains(r#""Authorization": "***""#), "{shown}");

        let err = refused(
            r#"websocket = { url = "ws://h/ws", headers = { "sec-websocket-key" = "x" } }"#,
        );
        assert!(
            err.contains("header `sec-websocket-key` is set by the WebSocket handshake"),
            "{err}"
        );
    }
}
