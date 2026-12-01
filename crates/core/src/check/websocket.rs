use std::{collections::BTreeMap, fmt};

use serde::{Deserialize, Serialize};

use super::{TlsPolicy, default_timeout, redact::header_names, redact_url, url_scheme};
use crate::{Interval, RuleError};

/// A WebSocket connection to `url`: the upgrade handshake must succeed and,
/// when set, `send` is sent and the first data message that comes back
/// must contain `expect`.
///
/// `url` may carry a token, in its userinfo or a query parameter:
/// [`fmt::Debug`] shows it as [`redact_url`] does, which hides both. Header
/// values often carry one too, so [`fmt::Debug`] shows only their names;
/// and the message sent is often the API's login, so it shows as `***`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WebSocketCheck {
    /// The URL to connect to, `ws://` or `wss://`.
    pub url: String,
    /// Extra headers sent with the upgrade request, as the HTTP check sends
    /// its own; the handshake's own headers
    /// ([`WebSocketCheck::HANDSHAKE_HEADERS`]) may not be set.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, String>,
    /// A text message to send once connected; nothing when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub send: Option<String>,
    /// Text the first data message from the server must contain; no message
    /// is awaited when left out, and `""` accepts any message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expect: Option<String>,
    /// How long connecting, the handshake and the exchange may take
    /// together; 10 seconds when left out.
    #[serde(default = "default_timeout")]
    pub timeout: Interval,
    /// Whether to verify a `wss://` server's certificate; verified when left
    /// out.
    #[serde(default)]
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

    /// The rules beyond the types: the URL is `ws://` or `wss://` and no
    /// header replaces one of [`Self::HANDSHAKE_HEADERS`].
    pub(super) fn check_rules(&self) -> Result<(), RuleError> {
        url_scheme(&self.url, &["ws", "wss"])?;
        let reserved = self.headers.keys().find(|name| {
            Self::HANDSHAKE_HEADERS.iter().any(|own| own.eq_ignore_ascii_case(name.trim()))
        });
        match reserved {
            Some(name) => {
                Err(RuleError::new(format!("header `{name}` is set by the WebSocket handshake")))
            }
            None => Ok(()),
        }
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
    use crate::check::{Check, parse_check as check};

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

        assert_eq!(full.check_rules(), Ok(()));
        let err = check(r#"websocket = { url = "https://h/ws" }"#).check_rules().unwrap_err();
        assert!(err.to_string().ends_with("must start with `ws://` or `wss://`"), "{err}");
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
        let err = check(r#"websocket = { url = "https://TOKEN@h/ws?token=s3cret" }"#)
            .check_rules()
            .unwrap_err()
            .to_string();
        assert!(!err.contains("TOKEN") && !err.contains("s3cret"), "{err}");
    }

    #[test]
    fn websocket_headers_round_trip_hide_their_values_and_leave_the_handshake_alone() {
        let with_headers = check(
            r#"websocket = { url = "wss://h/ws", headers = { Authorization = "Bearer s3cret", Host = "h.internal" } }"#,
        );
        let Check::WebSocket(ws) = &with_headers else { panic!("not websocket") };
        assert_eq!(ws.headers.get("Authorization").map(String::as_str), Some("Bearer s3cret"));
        assert_eq!(check(&toml::to_string(&with_headers).unwrap()), with_headers);
        assert_eq!(with_headers.check_rules(), Ok(()));
        let shown = format!("{ws:?}");
        assert!(!shown.contains("s3cret") && !shown.contains("h.internal"), "{shown}");
        assert!(shown.contains(r#""Authorization": "***""#), "{shown}");

        let err =
            check(r#"websocket = { url = "ws://h/ws", headers = { "sec-websocket-key" = "x" } }"#)
                .check_rules()
                .unwrap_err();
        assert_eq!(err.to_string(), "header `sec-websocket-key` is set by the WebSocket handshake");
    }
}
