//! Why a notification was not sent.

use std::error::Error;
use std::fmt;

use crate::TemplateError;

/// Why a [`Notifier`](crate::Notifier) did not send a notification; the
/// `Display` text is what the notification log keeps.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum SendError {
    /// A template of the receiver failed to render.
    Render(TemplateError),
    /// The notification names a receiver this notifier does not send for.
    UnknownReceiver(String),
    /// Nothing was sent: the message or the client could not be set up.
    Setup(String),
    /// The receiver was not reached: connection, TLS or request failed.
    Transport(String),
    /// The receiver did not answer in time.
    Timeout(String),
    /// The receiver answered and refused the notification.
    Rejected {
        /// What it answered, such as `HTTP 404 Not Found` and the body start.
        message: String,
        /// An HTTP 5xx or 429, or an SMTP 4xx reply.
        transient: bool,
    },
}

impl SendError {
    /// Whether the same send may pass if tried again.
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

/// No source: [`SendError::Render`] already prints the template error, so a
/// source would print it twice in a walked chain.
impl Error for SendError {}

impl From<TemplateError> for SendError {
    fn from(e: TemplateError) -> Self {
        Self::Render(e)
    }
}

/// `err` and its sources, outermost first, joined by `: `.
pub(crate) fn chain(err: &dyn Error) -> String {
    let mut text = err.to_string();
    let mut source = err.source();
    while let Some(cause) = source {
        text.push_str(": ");
        text.push_str(&cause.to_string());
        source = cause.source();
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Template;

    #[test]
    fn a_render_error_appears_once_in_the_chain() {
        let template = Template::try_from("{{ unclosed".to_owned()).unwrap_err();
        let cause = template.to_string();
        let printed = chain(&SendError::from(template));
        assert_eq!(printed.matches(cause.as_str()).count(), 1, "{printed}");
    }
}
