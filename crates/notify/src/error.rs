//! Why a notification was not sent.

use std::error::Error;
use std::fmt;

use crate::TemplateError;

/// Why a [`Notifier`](crate::Notifier) did not send a notification.
///
/// The variant says what failed; [`SendError::is_transient`] says whether
/// trying again may help. The `Display` text is what the notification log
/// keeps.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum SendError {
    /// A template of the receiver failed to render.
    Render(TemplateError),
    /// The notification names a receiver this notifier does not send for.
    UnknownReceiver(String),
    /// Nothing was sent: the message or the client could not be set up.
    Setup(String),
    /// The receiver was not reached: the connection, TLS or the request
    /// failed before an answer.
    Transport(String),
    /// The receiver did not answer in time.
    Timeout(String),
    /// The receiver answered and refused the notification.
    Rejected {
        /// What it answered, such as `HTTP 404 Not Found` and the start
        /// of the body, or the SMTP server's reply.
        message: String,
        /// Whether it may accept it later: an HTTP 5xx or 429, or an SMTP
        /// 4xx reply.
        transient: bool,
    },
}

impl SendError {
    /// Whether the same send may pass if tried again: no answer at all, or
    /// a refusal the receiver marks as temporary.
    #[must_use]
    pub const fn is_transient(&self) -> bool {
        matches!(
            self,
            Self::Transport(_) | Self::Timeout(_) | Self::Rejected { transient: true, .. }
        )
    }
}

impl fmt::Display for SendError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Render(e) => e.fmt(f),
            Self::UnknownReceiver(name) => write!(f, "no receiver is called `{name}`"),
            Self::Setup(message)
            | Self::Transport(message)
            | Self::Timeout(message)
            | Self::Rejected { message, .. } => f.write_str(message),
        }
    }
}

impl Error for SendError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Render(e) => Some(e),
            _ => None,
        }
    }
}

impl From<TemplateError> for SendError {
    fn from(e: TemplateError) -> Self {
        Self::Render(e)
    }
}
