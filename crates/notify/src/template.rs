//! Notification templates: minijinja, with a default per receiver kind.
//!
//! A template sees a [`Context`] that mirrors Alertmanager's template data:
//! `status`, `receiver`, `alerts` (each with `status`, `labels`,
//! `annotations`, `startsAt`, `endsAt`, `generatorURL` and
//! `fingerprint`), `groupLabels`, `commonLabels`, `commonAnnotations`,
//! `externalURL` (`VALYCHECK_BASE_URL`) and `groupKey`. The same context,
//! as JSON, is Alertmanager's webhook body (version 4), which is the
//! webhook receiver's default body.
//!
//! Email has a default subject, plain-text body and HTML body; a webhook a
//! default body. A receiver's `subject`, `body` or `html` overrides them.
//! An email's HTML body is rendered with HTML escaping, so label values
//! cannot inject markup. A user template is
//! compiled and rendered against a sample notification when the config
//! loads, so a broken one fails there and not at the first alert.

use std::error::Error;
use std::fmt;

use jiff::Timestamp;
use minijinja::{AutoEscape, Environment};
use serde::{Deserialize, Serialize};
use valycheck_core::Labels;

use crate::{Alert, AlertState, Annotations, EmailReceiver, Notification, WebhookReceiver};

/// The default email subject, as Alertmanager's: the status, the count of
/// firing alerts, and the group's label values.
pub const DEFAULT_EMAIL_SUBJECT: &str = "[{{ status | upper }}\
{% if status == \"firing\" %}:{{ alerts | selectattr(\"status\", \"eq\", \"firing\") | list | length }}{% endif %}] \
{% for name, value in groupLabels | items %}{{ value }}{% if not loop.last %} {% endif %}{% endfor %}";

/// The default email body: one paragraph per alert, then a link.
pub const DEFAULT_EMAIL_BODY: &str = "\
{% for alert in alerts -%}
[{{ alert.status | upper }}] {{ alert.annotations.summary or alert.labels.monitor }}
Started: {{ alert.startsAt }}
{% if alert.status == \"resolved\" %}Ended: {{ alert.endsAt }}
{% endif %}Labels:
{% for name, value in alert.labels | items %}  {{ name }} = {{ value }}
{% endfor %}
{% endfor -%}
{% if externalURL %}{{ externalURL }}
{% endif %}";

/// The default HTML email body: the plain-text body's content as HTML.
pub const DEFAULT_EMAIL_HTML: &str = "\
<!DOCTYPE html>
<html>
<body style=\"font-family: sans-serif\">
{% for alert in alerts -%}
<h3>[{{ alert.status | upper }}] {{ alert.annotations.summary or alert.labels.monitor }}</h3>
<p>Started: {{ alert.startsAt }}{% if alert.status == \"resolved\" %}<br>Ended: {{ alert.endsAt }}{% endif %}</p>
<table>
{% for name, value in alert.labels | items %}<tr><td>{{ name }}</td><td>{{ value }}</td></tr>
{% endfor -%}
</table>
{% endfor -%}
{% if externalURL %}<p><a href=\"{{ externalURL }}\">{{ externalURL }}</a></p>
{% endif -%}
</body>
</html>
";

/// What Alertmanager writes as the end of an alert still firing.
const NO_END: &str = "0001-01-01T00:00:00Z";

/// A template that failed to compile or render: minijinja's message, with
/// its location in the template.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateError(String);

impl fmt::Display for TemplateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid template: {}", self.0)
    }
}

impl Error for TemplateError {}

/// A user template, checked when the config loads.
#[derive(Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct Template(String);

impl Template {
    /// The template as written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Renders the template with `context`.
    ///
    /// # Errors
    ///
    /// The template's error, such as a filter given the wrong value.
    pub fn render(&self, context: &Context) -> Result<String, TemplateError> {
        render(&self.0, context)
    }
}

impl fmt::Debug for Template {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Template").field(&self.0).finish()
    }
}

impl TryFrom<String> for Template {
    type Error = TemplateError;

    fn try_from(source: String) -> Result<Self, Self::Error> {
        render(&source, &Context::sample())?;
        Ok(Self(source))
    }
}

fn render(source: &str, context: &Context) -> Result<String, TemplateError> {
    render_in(&Environment::new(), source, context)
}

/// Renders `source` with every value HTML-escaped.
fn render_html(source: &str, context: &Context) -> Result<String, TemplateError> {
    let mut env = Environment::new();
    env.set_auto_escape_callback(|_| AutoEscape::Html);
    render_in(&env, source, context)
}

fn render_in(
    env: &Environment<'_>,
    source: &str,
    context: &Context,
) -> Result<String, TemplateError> {
    env.render_str(source, minijinja::value::Serde(context))
        .map_err(|e| TemplateError(format!("{e:#}")))
}

/// The source of `own`, or `default` without one.
fn pick<'a>(own: Option<&'a Template>, default: &'a str) -> &'a str {
    own.map_or(default, Template::as_str)
}

/// An email ready to send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmailMessage {
    /// The subject line.
    pub subject: String,
    /// The plain-text body.
    pub body: String,
    /// The HTML body, sent beside the plain text.
    pub html: String,
}

impl EmailReceiver {
    /// The email for `context`, from the receiver's templates or the
    /// defaults.
    ///
    /// # Errors
    ///
    /// When a template fails to render.
    pub fn render(&self, context: &Context) -> Result<EmailMessage, TemplateError> {
        Ok(EmailMessage {
            subject: render(pick(self.subject(), DEFAULT_EMAIL_SUBJECT), context)?,
            body: render(pick(self.body(), DEFAULT_EMAIL_BODY), context)?,
            html: render_html(pick(self.html(), DEFAULT_EMAIL_HTML), context)?,
        })
    }
}

impl WebhookReceiver {
    /// The request body for `context`: the receiver's `body` template, or
    /// by default Alertmanager's webhook JSON.
    ///
    /// # Errors
    ///
    /// When the template fails to render.
    pub fn render(&self, context: &Context) -> Result<String, TemplateError> {
        match &self.body {
            Some(template) => template.render(context),
            None => serde_json::to_string(context).map_err(|e| TemplateError(e.to_string())),
        }
    }
}

/// What a template sees, named as in Alertmanager; serialized, it is
/// Alertmanager's webhook body (version 4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Context {
    version: &'static str,
    group_key: String,
    truncated_alerts: u32,
    status: &'static str,
    receiver: String,
    group_labels: Labels,
    common_labels: Labels,
    common_annotations: Annotations,
    #[serde(rename = "externalURL")]
    external_url: String,
    alerts: Vec<AlertContext>,
}

/// One alert in a [`Context`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
struct AlertContext {
    status: &'static str,
    labels: Labels,
    annotations: Annotations,
    starts_at: String,
    ends_at: String,
    #[serde(rename = "generatorURL")]
    generator_url: String,
    fingerprint: String,
}

const fn status(state: AlertState) -> &'static str {
    match state {
        AlertState::Firing => "firing",
        AlertState::Resolved => "resolved",
    }
}

impl Context {
    /// The context of `notification`, linking to `external_url`, the base
    /// URL valycheck is reached at (empty when unset).
    #[must_use]
    pub fn new(notification: &Notification, external_url: &str) -> Self {
        let alerts = &notification.alerts;
        Self {
            version: "4",
            group_key: notification.group_key.to_string(),
            truncated_alerts: 0,
            status: status(notification.status()),
            receiver: notification.receiver.clone(),
            group_labels: notification.group_labels.clone(),
            common_labels: common(alerts.iter().map(Alert::labels)),
            common_annotations: common(alerts.iter().map(Alert::annotations)),
            external_url: external_url.to_owned(),
            alerts: alerts
                .iter()
                .map(|alert| AlertContext {
                    status: status(alert.state()),
                    labels: alert.labels().clone(),
                    annotations: alert.annotations().clone(),
                    starts_at: alert.started_at().to_string(),
                    ends_at: alert.ended_at().map_or_else(|| NO_END.to_owned(), |t| t.to_string()),
                    generator_url: external_url.to_owned(),
                    fingerprint: alert.fingerprint().to_string(),
                })
                .collect(),
        }
    }

    /// A notification with every field set, one alert firing and one
    /// resolved, to check user templates against.
    fn sample() -> Self {
        let at = |secs| Timestamp::from_second(secs).unwrap_or(Timestamp::UNIX_EPOCH);
        let alert = |name: &str, ended| {
            let labels = Labels::from([
                ("alertname".to_owned(), crate::ALERTNAME_DOWN.to_owned()),
                ("monitor".to_owned(), name.to_owned()),
                ("kind".to_owned(), "http".to_owned()),
                ("env".to_owned(), "prod".to_owned()),
            ]);
            let summary = Annotations::from([("summary".to_owned(), format!("{name} is down"))]);
            Alert::restore(labels, summary, at(1_800_000_000), ended)
        };
        let notification = Notification {
            receiver: "sample".to_owned(),
            group_key: crate::GroupKey::from_stored("1:{env=\"prod\"}".to_owned()),
            group_labels: Labels::from([("env".to_owned(), "prod".to_owned())]),
            alerts: vec![alert("api", None), alert("db", Some(at(1_800_000_600)))],
        };
        Self::new(&notification, "https://valycheck.example.com")
    }
}

/// The entries every map in `maps` has with the same value; none when
/// there are no maps.
fn common<'a>(mut maps: impl Iterator<Item = &'a Labels>) -> Labels {
    let Some(first) = maps.next() else {
        return Labels::new();
    };
    let mut shared = first.clone();
    for map in maps {
        shared.retain(|name, value| map.get(name) == Some(value));
    }
    shared
}

#[cfg(test)]
mod tests {
    use valycheck_core::Monitor;

    use super::*;
    use crate::{GroupKey, NamedReceiver, Receiver};

    fn monitor(name: &str) -> Monitor {
        let toml = format!(
            "name = \"{name}\"\ninterval = \"30s\"\nlabels = {{ env = \"prod\", team = \"{name}\" }}\n\
             check = {{ tcp = {{ host = \"{name}.internal\", port = 443 }} }}"
        );
        toml::from_str(&toml).unwrap()
    }

    fn at(secs: i64) -> Timestamp {
        Timestamp::from_second(secs.checked_add(1_800_000_000).unwrap()).unwrap()
    }

    /// Two alerts grouped by `env`: api firing, and db too unless
    /// `db_resolved`; api always resolved when `all_resolved`.
    fn context(db_resolved: bool, all_resolved: bool) -> Context {
        let mut api = Alert::firing(&monitor("api"), at(0));
        let mut db = Alert::firing(&monitor("db"), at(30));
        if db_resolved || all_resolved {
            db.resolve(at(300));
        }
        if all_resolved {
            api.resolve(at(600));
        }
        let notification = Notification {
            receiver: "oncall".into(),
            group_key: GroupKey::from_stored(r#"1:{env="prod"}"#.into()),
            group_labels: Labels::from([("env".into(), "prod".into())]),
            alerts: vec![api, db],
        };
        Context::new(&notification, "https://up.example.com")
    }

    fn email(extra: &str) -> Result<EmailReceiver, String> {
        let toml = format!(
            "[[receiver]]\nname = \"mail\"\nemail = {{ to = [\"ops@example.com\"]{extra} }}"
        );
        match parse(&toml)? {
            Receiver::Email(email) => Ok(email),
            other => Err(format!("not an email receiver: {other:?}")),
        }
    }

    fn parse(toml: &str) -> Result<Receiver, String> {
        #[derive(Debug, Deserialize)]
        struct File {
            receiver: Vec<NamedReceiver>,
        }
        let mut file: File = toml::from_str(toml).map_err(|e| e.to_string())?;
        Ok(file.receiver.remove(0).receiver)
    }

    #[test]
    fn default_email_firing() {
        let message = email("").unwrap().render(&context(false, false)).unwrap();
        insta::assert_snapshot!(format!("Subject: {}\n\n{}", message.subject, message.body));
    }

    #[test]
    fn default_email_partly_resolved() {
        let message = email("").unwrap().render(&context(true, false)).unwrap();
        insta::assert_snapshot!(format!("Subject: {}\n\n{}", message.subject, message.body));
    }

    #[test]
    fn default_email_resolved() {
        let message = email("").unwrap().render(&context(true, true)).unwrap();
        insta::assert_snapshot!(format!("Subject: {}\n\n{}", message.subject, message.body));
    }

    #[test]
    fn default_email_html_partly_resolved() {
        let message = email("").unwrap().render(&context(true, false)).unwrap();
        insta::assert_snapshot!(message.html);
    }

    #[test]
    fn email_html_escapes_values() {
        let mail = email(", html = \"<p>{{ externalURL }}</p>\"").unwrap();
        let notification = Notification {
            receiver: "oncall".into(),
            group_key: GroupKey::from_stored("1:{}".into()),
            group_labels: Labels::new(),
            alerts: vec![Alert::firing(&monitor("api"), at(0))],
        };
        let message = mail.render(&Context::new(&notification, "https://up/?a=<b>&c")).unwrap();
        assert_eq!(message.html, "<p>https:&#x2f;&#x2f;up&#x2f;?a=&lt;b&gt;&amp;c</p>");
        assert!(message.body.ends_with("https://up/?a=<b>&c\n"), "{}", message.body);
    }

    #[test]
    fn default_webhook_body_is_alertmanagers_json() {
        let Receiver::Webhook(hook) =
            parse("[[receiver]]\nname = \"h\"\nwebhook = { url = \"http://h\" }").unwrap()
        else {
            panic!("not a webhook");
        };
        let body = hook.render(&context(true, false)).unwrap();
        let json: serde_json::Value = serde_json::from_str(&body).unwrap();
        insta::assert_snapshot!(serde_json::to_string_pretty(&json).unwrap());
    }

    #[test]
    fn user_templates_override_the_defaults() {
        let mail = email(
            ", subject = \"{{ alerts | length }} {{ status }}\", body = \"{{ externalURL }}\"",
        )
        .unwrap();
        let message = mail.render(&context(false, false)).unwrap();
        assert_eq!(message.subject, "2 firing");
        assert_eq!(message.body, "https://up.example.com");
        let only_subject = email(", subject = \"hi\"").unwrap();
        let message = only_subject.render(&context(false, false)).unwrap();
        assert_eq!(message.body, email("").unwrap().render(&context(false, false)).unwrap().body);

        let toml = "[[receiver]]\nname = \"h\"\nwebhook = { url = \"http://h\", body = '''\
{\"text\": {{ (commonLabels.env ~ \" \" ~ status) | tojson }}}''' }";
        let Receiver::Webhook(hook) = parse(toml).unwrap() else { panic!("not a webhook") };
        assert_eq!(hook.render(&context(false, false)).unwrap(), r#"{"text": "prod firing"}"#);
    }

    #[test]
    fn a_broken_template_fails_at_load() {
        for (extra, needle) in [
            (", subject = \"{{ status \"", "invalid template"),
            (", body = \"{% for a in alerts %}\"", "invalid template"),
            (", body = \"{{ status | nosuchfilter }}\"", "nosuchfilter"),
            (", body = \"{{ alerts | join(1, 2, 3) }}\"", "invalid template"),
        ] {
            let err = email(extra).unwrap_err();
            assert!(err.contains(needle), "{extra}: {err}");
        }
        let err =
            parse("[[receiver]]\nname = \"h\"\nwebhook = { url = \"http://h\", body = \"{{\" }")
                .unwrap_err();
        assert!(err.contains("invalid template"), "{err}");
        // Templates are not for the Alertmanager receiver.
        let err = parse(
            "[[receiver]]\nname = \"a\"\nalertmanager = { url = \"http://a\", body = \"x\" }",
        )
        .unwrap_err();
        assert!(err.contains("unknown field `body`"), "{err}");
    }

    #[test]
    fn common_labels_are_shared_by_every_alert() {
        let ctx = context(false, false);
        assert_eq!(
            ctx.common_labels,
            Labels::from([
                ("alertname".into(), "MonitorDown".into()),
                ("env".into(), "prod".into()),
                ("kind".into(), "tcp".into()),
            ])
        );
        assert_eq!(ctx.common_annotations, Annotations::new());
        assert_eq!(common(std::iter::empty()), Labels::new());
    }

    #[test]
    fn the_defaults_render_the_sample() {
        let sample = Context::sample();
        for source in [DEFAULT_EMAIL_SUBJECT, DEFAULT_EMAIL_BODY, DEFAULT_EMAIL_HTML] {
            Template::try_from(source.to_owned()).unwrap().render(&sample).unwrap();
        }
    }
}
