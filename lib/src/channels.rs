//! THE DESTINATIONS: one typed configuration per `kind`, what is missing
//! or wrong with it ([`Channel::problems`]), where it delivers without a
//! secret ([`Channel::target`]), and the delivery ([`send_with`]).
//!
//! Every web destination takes `timeout_secs` (default 10) and `retries`
//! (default 2: a connection error, 408, 429 or 5xx is tried again).

use std::collections::BTreeMap;
use std::time::Duration;

use serde::Deserialize;

use crate::{is_reference, resolve, Event, State};

pub(crate) const TIMEOUT: Duration = Duration::from_secs(10);

pub(crate) fn timeout(secs: Option<u64>) -> Duration {
    secs.map(Duration::from_secs).unwrap_or(TIMEOUT)
}

/// `none | starttls | tls`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tls {
    /// plain SMTP (a local relay; mailpit in the tests)
    None,
    /// upgrade with STARTTLS (port 587) — the default
    #[default]
    Starttls,
    /// TLS from the first byte (port 465)
    Tls,
}

/// `kind = "smtp"` — a text mail.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Smtp {
    pub host: String,
    #[serde(default)]
    pub port: Option<u16>,
    #[serde(default)]
    pub tls: Tls,
    pub from: String,
    pub to: Vec<String>,
    #[serde(default)]
    pub username: Option<String>,
    /// a REFERENCE: `env:NAME` | `file:PATH`
    #[serde(default)]
    pub password: Option<String>,
    /// put before every subject (default `[AO]`)
    #[serde(default)]
    pub subject_prefix: Option<String>,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
}

impl Smtp {
    pub fn port(&self) -> u16 {
        self.port.unwrap_or(match self.tls {
            Tls::None => 25,
            Tls::Starttls => 587,
            Tls::Tls => 465,
        })
    }
}

/// `kind = "webhook"` — the event as JSON; a Bearer token and an
/// HMAC-SHA256 signature (`X-AO-Signature: sha256=<hex>` over
/// `<X-AO-Timestamp>.<body>`), both by reference.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Webhook {
    /// plain or a reference
    pub url: String,
    /// a REFERENCE; sent as `Authorization: Bearer …`
    #[serde(default)]
    pub token: Option<String>,
    /// a REFERENCE: the shared secret the receiver checks the signature with
    #[serde(default)]
    pub hmac_secret: Option<String>,
    /// extra headers (plain values — a secret goes in `token`)
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
    #[serde(default)]
    pub retries: Option<u32>,
}

/// The chat products of the older `kind = "chat"` form.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Flavor {
    Slack,
    Mattermost,
    Teams,
}

impl Flavor {
    pub fn word(self) -> &'static str {
        match self {
            Flavor::Slack => "slack",
            Flavor::Mattermost => "mattermost",
            Flavor::Teams => "teams",
        }
    }
}

/// `kind = "chat"` with a `flavor` — the same as `kind = "slack" |
/// "mattermost" | "teams"`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Chat {
    pub flavor: Flavor,
    pub url: String,
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub channel: Option<String>,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
}

/// `kind = "slack"` — an incoming webhook, a Block Kit message.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Slack {
    /// the incoming-webhook URL — it carries its own secret: a reference is better
    pub url: String,
    #[serde(default)]
    pub channel: Option<String>,
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub icon_emoji: Option<String>,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
    #[serde(default)]
    pub retries: Option<u32>,
}

/// `kind = "teams"` — a Teams workflow's "When a Teams webhook request is
/// received" URL (Workflows / Power Automate), an Adaptive Card message.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Teams {
    pub url: String,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
    #[serde(default)]
    pub retries: Option<u32>,
}

/// `kind = "mattermost"` — an incoming webhook, a message with an attachment.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mattermost {
    pub url: String,
    #[serde(default)]
    pub channel: Option<String>,
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub icon_url: Option<String>,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
    #[serde(default)]
    pub retries: Option<u32>,
}

/// `kind = "matrix"` — a room message through the client-server API.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Matrix {
    /// `https://matrix.example.org`
    pub homeserver: String,
    /// a room id (`!abc:example.org`) or alias (`#ops:example.org`)
    pub room: String,
    /// a REFERENCE: the bot account's access token
    pub access_token: String,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
    #[serde(default)]
    pub retries: Option<u32>,
}

/// `kind = "pagerduty"` — Events API v2: trigger, and resolve by the dedup key.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pagerduty {
    /// a REFERENCE: the integration's routing key
    pub routing_key: String,
    /// default `https://events.pagerduty.com/v2/enqueue` (EU: events.eu.pagerduty.com)
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
    #[serde(default)]
    pub retries: Option<u32>,
}

pub const PAGERDUTY_URL: &str = "https://events.pagerduty.com/v2/enqueue";

/// `opsgenie | jsm`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OpsFlavor {
    #[default]
    Opsgenie,
    /// Jira Service Management operations (the Opsgenie alerts API under Atlassian)
    Jsm,
}

/// `kind = "opsgenie"` — an alert (create; close by its alias = the dedup key).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Opsgenie {
    /// a REFERENCE: the API integration's key (`Authorization: GenieKey …`)
    pub api_key: String,
    #[serde(default)]
    pub flavor: OpsFlavor,
    /// default `https://api.opsgenie.com` (EU `https://api.eu.opsgenie.com`);
    /// jsm: `https://api.atlassian.com/jsm/ops/integration`
    #[serde(default)]
    pub url: Option<String>,
    /// teams the alert goes to (responders of type team)
    #[serde(default)]
    pub teams: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
    #[serde(default)]
    pub retries: Option<u32>,
}

/// `kind = "alertmanager"` — POST /api/v2/alerts; resolve sends `endsAt`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Alertmanager {
    /// the Alertmanager base URL (`http://alertmanager:9093`)
    pub url: String,
    /// a REFERENCE: a Bearer token (a proxy in front)
    #[serde(default)]
    pub token: Option<String>,
    #[serde(default)]
    pub username: Option<String>,
    /// a REFERENCE
    #[serde(default)]
    pub password: Option<String>,
    /// labels added to every alert (`team = "ops"`)
    #[serde(default)]
    pub labels: BTreeMap<String, String>,
    /// how long a trigger stays firing without its resolution (`endsAt`;
    /// default 24 hours — Alertmanager ends an alert without one after its
    /// own resolve_timeout)
    #[serde(default)]
    pub active_hours: Option<u64>,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
    #[serde(default)]
    pub retries: Option<u32>,
}

/// `kind = "twilio"` — an SMS per recipient (Programmable Messaging).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Twilio {
    pub account_sid: String,
    /// a REFERENCE
    pub auth_token: String,
    /// the sending number (E.164) — or `messaging_service_sid`
    #[serde(default)]
    pub from: Option<String>,
    #[serde(default)]
    pub messaging_service_sid: Option<String>,
    /// E.164 numbers
    pub to: Vec<String>,
    /// default `https://api.twilio.com`
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
    #[serde(default)]
    pub retries: Option<u32>,
}

/// `kind = "sns"` — AWS SNS Publish (SigV4): an SMS to each number, or a topic.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sns {
    pub region: String,
    /// plain or a reference
    pub access_key_id: String,
    /// a REFERENCE
    pub secret_access_key: String,
    /// a REFERENCE (temporary credentials)
    #[serde(default)]
    pub session_token: Option<String>,
    /// E.164 numbers, each sent an SMS
    #[serde(default)]
    pub phone_numbers: Vec<String>,
    /// or a topic its subscribers get it from
    #[serde(default)]
    pub topic_arn: Option<String>,
    /// `Transactional` (default) | `Promotional`
    #[serde(default)]
    pub sms_type: Option<String>,
    #[serde(default)]
    pub sender_id: Option<String>,
    /// default `https://sns.<region>.amazonaws.com/`
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
    #[serde(default)]
    pub retries: Option<u32>,
}

/// `kind = "ntfy"` — a push message to a topic (self-hosted or ntfy.sh).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ntfy {
    /// default `https://ntfy.sh`
    #[serde(default)]
    pub url: Option<String>,
    pub topic: String,
    /// a REFERENCE: an access token; none and no username = anonymous
    #[serde(default)]
    pub token: Option<String>,
    #[serde(default)]
    pub username: Option<String>,
    /// a REFERENCE
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
    #[serde(default)]
    pub retries: Option<u32>,
}

/// `kind = "gotify"` — a message to a Gotify server's application.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Gotify {
    pub url: String,
    /// a REFERENCE: the application token
    pub token: String,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
    #[serde(default)]
    pub retries: Option<u32>,
}

/// `udp | tcp | tls`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Transport {
    #[default]
    Udp,
    Tcp,
    Tls,
}

/// `rfc5424 | cef`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SyslogFormat {
    #[default]
    Rfc5424,
    /// the message part is an ArcSight CEF record
    Cef,
}

/// `kind = "syslog"` — RFC 5424 over UDP, TCP (octet counting) or TLS (RFC 5425).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Syslog {
    /// `host:port` (default port 514; TLS 6514)
    pub address: String,
    #[serde(default)]
    pub transport: Transport,
    #[serde(default)]
    pub format: SyslogFormat,
    /// `user` (default), `daemon`, `auth`, `local0` … `local7`
    #[serde(default)]
    pub facility: Option<String>,
    /// default `ao`
    #[serde(default)]
    pub app_name: Option<String>,
    /// default `ao@32473` (the documentation enterprise number; set your own)
    #[serde(default)]
    pub sd_id: Option<String>,
    /// TLS: a PEM file of the CA(s) that signed the collector's certificate
    /// (default: the public web roots)
    #[serde(default)]
    pub ca_file: Option<String>,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
}

/// `cli | rest`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Via {
    /// `aoex-ifsv incident open | resolve` on this host
    #[default]
    Cli,
    /// ifsv's REST API (`aoex ifsv serve`) with a service account's token
    Rest,
}

/// `kind = "ifsv"` — an incident in AO's own ICT service management (ICSV, stored by ifsv); the resolving event
/// resolves it.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ifsv {
    #[serde(default)]
    pub via: Via,
    /// rest: ifsv's base URL (`https://ifsv.example.com:7860`)
    #[serde(default)]
    pub url: Option<String>,
    /// rest: a REFERENCE — the service account's session token
    #[serde(default)]
    pub token: Option<String>,
    /// cli: the binary (default `AO_IFSV_BIN`, else `aoex-ifsv`)
    #[serde(default)]
    pub bin: Option<String>,
    /// cli: the store (default ifsv's own)
    #[serde(default)]
    pub store: Option<String>,
    /// the service the incident is for (selects its SLA policy)
    #[serde(default)]
    pub service: Option<String>,
    /// the CI it is anchored to; default the event's `asset` field, if any
    #[serde(default)]
    pub ci: Option<String>,
    #[serde(default)]
    pub assignee: Option<String>,
    /// the incident's category (the desk's category list; routes it to an
    /// assignment group); default the event's `category` field, if any
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
    #[serde(default)]
    pub retries: Option<u32>,
}

/// One destination.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Channel {
    Smtp(Smtp),
    Webhook(Webhook),
    Chat(Chat),
    Slack(Slack),
    Teams(Teams),
    Mattermost(Mattermost),
    Matrix(Matrix),
    Pagerduty(Pagerduty),
    Opsgenie(Opsgenie),
    Alertmanager(Alertmanager),
    Twilio(Twilio),
    Sns(Sns),
    Ntfy(Ntfy),
    Gotify(Gotify),
    Syslog(Syslog),
    Ifsv(Ifsv),
    Servicenow(crate::servicenow::Servicenow),
}

/// Every `kind`, for the messages that list them.
pub const KINDS: &str = "smtp | webhook | slack | teams | mattermost | matrix | pagerduty | opsgenie | alertmanager | twilio | sns | ntfy | gotify | syslog | ifsv | servicenow";

impl Channel {
    pub fn kind(&self) -> &'static str {
        match self {
            Channel::Smtp(_) => "smtp",
            Channel::Webhook(_) => "webhook",
            Channel::Chat(_) => "chat",
            Channel::Slack(_) => "slack",
            Channel::Teams(_) => "teams",
            Channel::Mattermost(_) => "mattermost",
            Channel::Matrix(_) => "matrix",
            Channel::Pagerduty(_) => "pagerduty",
            Channel::Opsgenie(_) => "opsgenie",
            Channel::Alertmanager(_) => "alertmanager",
            Channel::Twilio(_) => "twilio",
            Channel::Sns(_) => "sns",
            Channel::Ntfy(_) => "ntfy",
            Channel::Gotify(_) => "gotify",
            Channel::Syslog(_) => "syslog",
            Channel::Ifsv(_) => "ifsv",
            Channel::Servicenow(_) => "servicenow",
        }
    }

    /// Does it close what a trigger opened (`Action::Resolve`)?
    pub fn resolves(&self) -> bool {
        matches!(self, Channel::Pagerduty(_) | Channel::Opsgenie(_) | Channel::Alertmanager(_) | Channel::Ifsv(_) | Channel::Servicenow(_))
    }

    /// Where it delivers, without a secret (a referenced URL shows its
    /// reference, a plain one its scheme and host).
    pub fn target(&self) -> String {
        match self {
            Channel::Smtp(s) => format!("{} → {}:{} ({})", s.to.join(", "), s.host, s.port(), tls_word(s.tls)),
            Channel::Webhook(w) => format!("{}{}", shown_url(&w.url), if w.hmac_secret.is_some() { " (signed)" } else { "" }),
            Channel::Chat(c) => format!("{} {}", c.flavor.word(), shown_url(&c.url)),
            Channel::Slack(c) => shown_url(&c.url),
            Channel::Teams(c) => shown_url(&c.url),
            Channel::Mattermost(c) => shown_url(&c.url),
            Channel::Matrix(m) => format!("{} {}", m.room, shown_url(&m.homeserver)),
            Channel::Pagerduty(p) => format!("events v2 {}", shown_url(p.url.as_deref().unwrap_or(PAGERDUTY_URL))),
            Channel::Opsgenie(o) => format!("{} {}", if o.flavor == OpsFlavor::Jsm { "jsm" } else { "opsgenie" }, shown_url(&crate::oncall::opsgenie_base(o))),
            Channel::Alertmanager(a) => shown_url(&a.url),
            Channel::Twilio(t) => format!("sms {} via twilio", t.to.join(", ")),
            Channel::Sns(s) => match &s.topic_arn {
                Some(t) => format!("sns topic {t}"),
                None => format!("sms {} via sns {}", s.phone_numbers.join(", "), s.region),
            },
            Channel::Ntfy(n) => format!("{} topic {}", shown_url(n.url.as_deref().unwrap_or(crate::push::NTFY_URL)), n.topic),
            Channel::Gotify(g) => shown_url(&g.url),
            Channel::Syslog(s) => format!("{} {} ({})", transport_word(s.transport), s.address, if s.format == SyslogFormat::Cef { "cef" } else { "rfc5424" }),
            Channel::Ifsv(s) => match s.via {
                Via::Cli => format!("incident via {}", s.bin.as_deref().unwrap_or("aoex-ifsv")),
                Via::Rest => format!("incident via {}", shown_url(s.url.as_deref().unwrap_or("?"))),
            },
            Channel::Servicenow(s) => s.target(),
        }
    }

    /// What is missing or wrong — each said with the key to set.
    pub fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        fn secret(out: &mut Vec<String>, key: &str, v: Option<&String>) {
            if let Some(v) = v {
                if !is_reference(v) {
                    out.push(format!("{key} is a secret — give it by reference (env:NAME, file:PATH, vault:…, credential:<name> or safe://…), never in plain configuration"));
                }
            }
        }
        match self {
            Channel::Smtp(s) => {
                secret(&mut out, "password", s.password.as_ref());
                if s.to.is_empty() {
                    out.push("`to` names nobody".into());
                }
                if s.password.is_some() && s.username.is_none() {
                    out.push("a password without a username".into());
                }
            }
            Channel::Webhook(w) => {
                secret(&mut out, "token", w.token.as_ref());
                secret(&mut out, "hmac_secret", w.hmac_secret.as_ref());
                if w.headers.keys().any(|h| h.eq_ignore_ascii_case("authorization")) {
                    out.push("an Authorization header is a secret — use `token` (by reference)".into());
                }
            }
            Channel::Chat(_) | Channel::Slack(_) | Channel::Teams(_) | Channel::Mattermost(_) | Channel::Gotify(_) | Channel::Alertmanager(_) => {}
            Channel::Matrix(m) => {
                secret(&mut out, "access_token", Some(&m.access_token));
                if !(m.room.starts_with('!') || m.room.starts_with('#')) || !m.room.contains(':') {
                    out.push(format!("room `{}`: a room id `!id:server` or an alias `#name:server`", m.room));
                }
            }
            Channel::Pagerduty(p) => secret(&mut out, "routing_key", Some(&p.routing_key)),
            Channel::Opsgenie(o) => secret(&mut out, "api_key", Some(&o.api_key)),
            Channel::Twilio(t) => {
                secret(&mut out, "auth_token", Some(&t.auth_token));
                if t.from.is_none() && t.messaging_service_sid.is_none() {
                    out.push("`from` (a sending number) or `messaging_service_sid` is missing".into());
                }
                if t.to.is_empty() {
                    out.push("`to` names no number".into());
                }
            }
            Channel::Sns(s) => {
                secret(&mut out, "secret_access_key", Some(&s.secret_access_key));
                secret(&mut out, "session_token", s.session_token.as_ref());
                if s.phone_numbers.is_empty() && s.topic_arn.is_none() {
                    out.push("`phone_numbers` or `topic_arn` is missing".into());
                }
            }
            Channel::Ntfy(n) => {
                secret(&mut out, "token", n.token.as_ref());
                secret(&mut out, "password", n.password.as_ref());
                if n.password.is_some() && n.username.is_none() {
                    out.push("a password without a username".into());
                }
            }
            Channel::Syslog(s) => {
                if let Some(f) = &s.facility {
                    if crate::syslog::facility(f).is_none() {
                        out.push(format!("facility `{f}`: kern | user | mail | daemon | auth | syslog | … | local0 … local7"));
                    }
                }
                if s.address.trim().is_empty() {
                    out.push("`address` (host:port) is missing".into());
                }
            }
            Channel::Servicenow(_) => {}
            Channel::Ifsv(s) => {
                secret(&mut out, "token", s.token.as_ref());
                if s.via == Via::Rest && s.url.is_none() {
                    out.push("via = \"rest\" needs `url` (ifsv's base URL)".into());
                }
                if s.via == Via::Rest && s.token.is_none() {
                    out.push("via = \"rest\" needs `token` (a service account's session, by reference)".into());
                }
            }
        }
        if let Channel::Alertmanager(a) = self {
            secret(&mut out, "token", a.token.as_ref());
            secret(&mut out, "password", a.password.as_ref());
        }
        if let Channel::Servicenow(s) = self {
            out.extend(s.problems());
        }
        if let Channel::Gotify(g) = self {
            secret(&mut out, "token", Some(&g.token));
        }
        out
    }

    /// Advice that refuses nothing.
    pub fn notes(&self) -> Vec<String> {
        let url = match self {
            Channel::Teams(t) => Some(&t.url),
            Channel::Chat(c) if c.flavor == Flavor::Teams => Some(&c.url),
            _ => None,
        };
        match url {
            Some(u) if !is_reference(u) && (u.contains(".webhook.office.com") || u.contains("outlook.office.com/webhook")) => {
                vec!["an Office 365 connector URL — Microsoft retires these connectors; create a Teams workflow (\"When a Teams webhook request is received\") and use its URL".into()]
            }
            _ => Vec::new(),
        }
    }
}

fn tls_word(t: Tls) -> &'static str {
    match t {
        Tls::None => "no tls",
        Tls::Starttls => "starttls",
        Tls::Tls => "tls",
    }
}

fn transport_word(t: Transport) -> &'static str {
    match t {
        Transport::Udp => "udp",
        Transport::Tcp => "tcp",
        Transport::Tls => "tls",
    }
}

pub(crate) fn shown_url(u: &str) -> String {
    if is_reference(u) {
        return u.to_string();
    }
    // scheme://host[:port] only: a path may carry the webhook's token
    match u.split_once("://") {
        Some((s, rest)) => format!("{s}://{}/…", rest.split('/').next().unwrap_or_default()),
        None => u.to_string(),
    }
}

/// Send `ev` through one channel: `Ok(what the far end said)`.
pub fn send(c: &Channel, ev: &Event) -> Result<String, String> {
    send_with(c, "channel", ev, &mut State::default())
}

/// [`send`] with the state stateful destinations keep, under the channel's
/// name.
pub fn send_with(c: &Channel, name: &str, ev: &Event, st: &mut State) -> Result<String, String> {
    match c {
        Channel::Smtp(s) => crate::smtp::send(s, ev),
        Channel::Webhook(w) => crate::chat::webhook(w, ev),
        Channel::Chat(ch) => crate::chat::legacy(ch, ev),
        Channel::Slack(s) => crate::chat::slack(s, ev),
        Channel::Teams(t) => crate::chat::teams(t, ev),
        Channel::Mattermost(m) => crate::chat::mattermost(m, ev),
        Channel::Matrix(m) => crate::chat::matrix(m, ev),
        Channel::Pagerduty(p) => crate::oncall::pagerduty(p, ev),
        Channel::Opsgenie(o) => crate::oncall::opsgenie(o, ev),
        Channel::Alertmanager(a) => crate::oncall::alertmanager(a, ev, st),
        Channel::Twilio(t) => crate::push::twilio(t, ev),
        Channel::Sns(s) => crate::push::sns(s, ev),
        Channel::Ntfy(n) => crate::push::ntfy(n, ev),
        Channel::Gotify(g) => crate::push::gotify(g, ev),
        Channel::Syslog(s) => crate::syslog::send(s, ev),
        Channel::Ifsv(s) => crate::ifsv::send(s, name, ev, st),
        Channel::Servicenow(s) => crate::servicenow::send(s, name, ev, st),
    }
}

/// A referenced value resolved (`Ok(None)` when it is not set).
pub(crate) fn opt(v: &Option<String>) -> Result<Option<String>, String> {
    v.as_deref().map(resolve).transpose()
}

#[cfg(test)]
mod tests {
    use crate::Config;

    #[test]
    fn every_kind_reads_and_says_what_is_missing() {
        let e = Config::parse("[channel.t]\nkind = \"twilio\"\naccount_sid = \"AC1\"\nauth_token = \"env:T\"\nto = [\"+491\"]\n").unwrap_err();
        assert!(e.contains("`from` (a sending number) or `messaging_service_sid` is missing"), "{e}");
        let e = Config::parse("[channel.p]\nkind = \"pagerduty\"\n").unwrap_err();
        assert!(e.contains("missing field `routing_key`"), "{e}");
        let e = Config::parse("[channel.m]\nkind = \"matrix\"\nhomeserver = \"http://h\"\nroom = \"ops\"\naccess_token = \"env:M\"\n").unwrap_err();
        assert!(e.contains("room `ops`"), "{e}");
        let e = Config::parse("[channel.s]\nkind = \"ifsv\"\nvia = \"rest\"\n").unwrap_err();
        assert!(e.contains("needs `url`") && e.contains("needs `token`"), "{e}");
        let e = Config::parse("[channel.g]\nkind = \"gotify\"\nurl = \"http://g\"\ntoken = \"Aplain\"\n").unwrap_err();
        assert!(e.contains("token is a secret"), "{e}");
        let e = Config::parse("[channel.s]\nkind = \"syslog\"\naddress = \"h:514\"\nfacility = \"nope\"\n").unwrap_err();
        assert!(e.contains("facility `nope`"), "{e}");
        let ok = Config::parse(
            r#"
[channel.a]
kind = "sns"
region = "eu-central-1"
access_key_id = "AKIDEXAMPLE"
secret_access_key = "env:AWS_SECRET"
phone_numbers = ["+4915100000000"]
[channel.b]
kind = "teams"
url = "https://x.webhook.office.com/webhookb2/abc"
[channel.c]
kind = "chat"
flavor = "mattermost"
url = "http://m/hooks/x"
"#,
        )
        .unwrap();
        assert_eq!(ok.channel["a"].target(), "sms +4915100000000 via sns eu-central-1");
        assert!(ok.notes()[0].contains("retires these connectors"));
    }
}
