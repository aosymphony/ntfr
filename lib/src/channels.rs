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

pub fn timeout(secs: Option<u64>) -> Duration {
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

/// The local mail relay (family mail, `aoex mail serve`): where an smtp
/// channel that names no host submits — plain SMTP on the node's loopback,
/// no login; the relay knows how mail leaves the estate.
pub const RELAY_HOST: &str = "127.0.0.1";
/// The relay's submission port (its setting `mail.submit.listen`, default
/// 127.0.0.1:2525).
pub const RELAY_PORT: u16 = 2525;

/// `kind = "smtp"` — a text mail.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Smtp {
    /// the server; empty (or left out) = the local mail relay
    /// ([`RELAY_HOST`]:[`RELAY_PORT`], no TLS)
    #[serde(default)]
    pub host: String,
    #[serde(default)]
    pub port: Option<u16>,
    /// none | starttls | tls; left out = starttls toward a named host,
    /// none toward the local relay
    #[serde(default)]
    pub tls: Option<Tls>,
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
    /// A mail to `to` through the local relay, from `from`.
    pub fn relay(from: String, to: Vec<String>) -> Smtp {
        Smtp { host: String::new(), port: None, tls: None, from, to, username: None, password: None, subject_prefix: None, timeout_secs: None }
    }
    /// Whether the channel submits to the local relay (it names no host).
    pub fn via_relay(&self) -> bool {
        self.host.trim().is_empty()
    }
    /// The server: the host named, else the local relay.
    pub fn host(&self) -> &str {
        if self.via_relay() { RELAY_HOST } else { self.host.trim() }
    }
    /// The TLS: the one named, else none toward the relay, starttls toward a host.
    pub fn tls(&self) -> Tls {
        self.tls.unwrap_or(if self.via_relay() { Tls::None } else { Tls::Starttls })
    }
    pub fn port(&self) -> u16 {
        self.port.unwrap_or(match (self.via_relay(), self.tls()) {
            (true, _) => RELAY_PORT,
            (false, Tls::None) => 25,
            (false, Tls::Starttls) => 587,
            (false, Tls::Tls) => 465,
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
    /// a REFERENCE: a REST API key (read access) — `sync acknowledgements`
    /// reads the incident's acknowledgement back with it; absent = nothing
    /// read back
    #[serde(default)]
    pub api_token: Option<String>,
    /// default `https://api.pagerduty.com` (EU: api.eu.pagerduty.com)
    #[serde(default)]
    pub api_url: Option<String>,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
    #[serde(default)]
    pub retries: Option<u32>,
}

pub const PAGERDUTY_URL: &str = "https://events.pagerduty.com/v2/enqueue";
pub const PAGERDUTY_API_URL: &str = "https://api.pagerduty.com";
/// The JSM Operations REST API (servers of its OpenAPI document).
pub const JSM_API_URL: &str = "https://api.atlassian.com/jsm/ops";

/// What `channels` says of a channel with `flavor = "opsgenie"` (or none).
pub const OPSGENIE_END: &str = "Opsgenie is no longer sold and its support ends on 2027-04-05: move the alerts to Jira Service Management Operations and set flavor = \"jsm\" (the same alert API under Atlassian; the way back reads JSM too)";

/// `opsgenie | jsm` — `jsm` is the one to write: Opsgenie's support ends on
/// 2027-04-05 (`aoex ntfr channels` says so of every `opsgenie` one).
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
    /// jsm, the way back (`sync acknowledgements`): the site's cloud id
    /// (the JSM Operations REST API is addressed per site)
    #[serde(default)]
    pub cloud_id: Option<String>,
    /// jsm, the way back: the Atlassian account (an email) of `api_token`
    #[serde(default)]
    pub api_user: Option<String>,
    /// jsm, the way back: a REFERENCE to an Atlassian API token of
    /// `api_user` with read access to the alerts (basic auth)
    #[serde(default)]
    pub api_token: Option<String>,
    /// jsm, the way back: default `https://api.atlassian.com/jsm/ops`
    #[serde(default)]
    pub api_url: Option<String>,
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

/// `kind = "google-chat"` — a Google Chat space's incoming webhook, a
/// `cardsV2` card with the text as fallback.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GoogleChat {
    /// the webhook URL (`…/v1/spaces/<space>/messages?key=…&token=…`) — it
    /// carries its own secret: a reference is better
    pub url: String,
    /// `true`: one thread per dedup key (`threadKey`), a resolution answers
    /// in its trigger's thread
    #[serde(default)]
    pub thread: bool,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
    #[serde(default)]
    pub retries: Option<u32>,
}

/// `kind = "rocketchat"` — an incoming webhook integration, a message with
/// an attachment in the severity's colour.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rocketchat {
    /// the integration's URL (`…/hooks/<id>/<token>`) — a reference is better
    pub url: String,
    /// `#channel` or `@user` (default: the integration's own)
    #[serde(default)]
    pub channel: Option<String>,
    /// the name shown as the sender
    #[serde(default)]
    pub alias: Option<String>,
    #[serde(default)]
    pub emoji: Option<String>,
    #[serde(default)]
    pub avatar: Option<String>,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
    #[serde(default)]
    pub retries: Option<u32>,
}

/// `kind = "discord"` — a channel webhook, an embed in the severity's colour.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Discord {
    /// `https://discord.com/api/webhooks/<id>/<token>` — a reference is better
    pub url: String,
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub avatar_url: Option<String>,
    /// post into this thread of a forum or text channel
    #[serde(default)]
    pub thread_id: Option<String>,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
    #[serde(default)]
    pub retries: Option<u32>,
}

/// A Telegram chat: a number (`-1001234567890`) or a public `@channelname`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum ChatId {
    Number(i64),
    Name(String),
}

impl ChatId {
    pub fn word(&self) -> String {
        match self {
            ChatId::Number(n) => n.to_string(),
            ChatId::Name(s) => s.clone(),
        }
    }
}

/// `kind = "telegram"` — the Bot API's `sendMessage`, HTML parse mode.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Telegram {
    /// a REFERENCE: the bot's token (`123456:ABC…`, from @BotFather)
    pub bot_token: String,
    pub chat_id: ChatId,
    /// a topic of a forum supergroup
    #[serde(default)]
    pub message_thread_id: Option<i64>,
    /// default `https://api.telegram.org` (a local Bot API server: its URL)
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
    #[serde(default)]
    pub retries: Option<u32>,
}

pub const TELEGRAM_URL: &str = "https://api.telegram.org";

/// `kind = "splunk-oncall"` (also `victorops`) — the REST endpoint
/// integration: an incident per dedup key (`entity_id`), RECOVERY on resolve.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SplunkOncall {
    /// a REFERENCE: the REST integration's API key (part of the URL path)
    pub api_key: String,
    /// the routing key that picks the escalation policy (plain)
    pub routing_key: String,
    /// default `https://alert.victorops.com/integrations/generic/20131114/alert`
    #[serde(default)]
    pub url: Option<String>,
    /// the way back (`sync acknowledgements`): REFERENCES to the API id and a read-only API key
    #[serde(default)]
    pub api_id: Option<String>,
    #[serde(default)]
    pub api_token: Option<String>,
    /// default `https://api.victorops.com`
    #[serde(default)]
    pub api_url: Option<String>,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
    #[serde(default)]
    pub retries: Option<u32>,
}

pub const SPLUNK_ONCALL_URL: &str = "https://alert.victorops.com/integrations/generic/20131114/alert";

/// `kind = "splunk-hec"` — Splunk's HTTP Event Collector: the event JSON as
/// `event`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SplunkHec {
    /// the collector's base URL (`https://splunk.example.com:8088`); a URL
    /// that already ends in `/services/collector…` is used as it is
    pub url: String,
    /// a REFERENCE: the HEC token (`Authorization: Splunk …`)
    pub token: String,
    /// default: the token's default index
    #[serde(default)]
    pub index: Option<String>,
    /// default `ao:notification`
    #[serde(default)]
    pub sourcetype: Option<String>,
    /// default `ao`
    #[serde(default)]
    pub source: Option<String>,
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

/// `2c | 3`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
pub enum SnmpVersion {
    #[default]
    #[serde(rename = "2c", alias = "v2c")]
    V2c,
    #[serde(rename = "3", alias = "v3")]
    V3,
}

/// `sha1 | sha256 | sha512` — the authentication of an SNMPv3 user
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SnmpAuth {
    Sha1,
    #[default]
    Sha256,
    Sha512,
}

/// `kind = "snmp"` — an SNMPv2-Trap or InformRequest over UDP to a network
/// management station ([`crate::snmp`]).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snmp {
    /// `host:port` (default port 162)
    pub address: String,
    /// `2c` (default) or `3`
    #[serde(default)]
    pub version: SnmpVersion,
    /// version 2c: the community, by reference
    #[serde(default)]
    pub community: Option<String>,
    /// an InformRequest that waits for the station's Response (version 2c);
    /// default: a trap
    #[serde(default)]
    pub inform: bool,
    /// version 3: the user of the user-based security model
    #[serde(default)]
    pub user: Option<String>,
    /// version 3: `sha256` (default), `sha512`, `sha1`
    #[serde(default)]
    pub auth_protocol: SnmpAuth,
    /// version 3: the authentication password, by reference
    #[serde(default)]
    pub auth_password: Option<String>,
    /// version 3: the privacy password (AES-128), by reference; none = authenticated, not encrypted
    #[serde(default)]
    pub priv_password: Option<String>,
    /// version 3: this sender's engine id in hex (default: the enterprise
    /// number and the host's name)
    #[serde(default)]
    pub engine_id: Option<String>,
    /// the subtree of the notifications and their objects (default
    /// `1.3.6.1.4.1.32473.1`, the documentation enterprise number; set your own)
    #[serde(default)]
    pub enterprise_oid: Option<String>,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
    /// an inform: further attempts without a response (default 2)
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
    #[serde(rename = "google-chat")]
    GoogleChat(GoogleChat),
    Rocketchat(Rocketchat),
    Discord(Discord),
    Telegram(Telegram),
    #[serde(rename = "splunk-oncall", alias = "victorops")]
    SplunkOncall(SplunkOncall),
    #[serde(rename = "splunk-hec")]
    SplunkHec(SplunkHec),
    Syslog(Syslog),
    Snmp(Snmp),
    /// a bus of the workflow engine: a trigger on it starts a card ([`crate::broker`])
    Broker(crate::broker::Broker),
    /// a service desk ([`crate::desk`]): a ticket per alert
    #[serde(skip)]
    Desk(crate::desk::Desk),
}

/// Every channel of a file; the kinds of [`crate::desk`] are read by their add-on.
pub(crate) fn read_all<'de, D: serde::Deserializer<'de>>(d: D) -> Result<BTreeMap<String, Channel>, D::Error> {
    use serde::de::Error;
    let mut out = BTreeMap::new();
    for (name, t) in BTreeMap::<String, toml::Table>::deserialize(d)? {
        let bad = |e: String| D::Error::custom(format!("channel {name}: {}", e.trim()));
        let c = match crate::desk::Desk::read(t.clone()).map_err(bad)? {
            Some(d) => Channel::Desk(d),
            None => Channel::deserialize(toml::Value::Table(t)).map_err(|e| bad(e.to_string()))?,
        };
        out.insert(name, c);
    }
    Ok(out)
}

/// Every `kind`, for the messages that list them.
pub const KINDS: &str = "smtp | webhook | slack | teams | mattermost | matrix | pagerduty | opsgenie | alertmanager | twilio | sns | ntfy | gotify | google-chat | rocketchat | discord | telegram | splunk-oncall | splunk-hec | syslog | snmp | broker | icsf | servicenow | jira-sm | jira | bmc";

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
            Channel::GoogleChat(_) => "google-chat",
            Channel::Rocketchat(_) => "rocketchat",
            Channel::Discord(_) => "discord",
            Channel::Telegram(_) => "telegram",
            Channel::SplunkOncall(_) => "splunk-oncall",
            Channel::SplunkHec(_) => "splunk-hec",
            Channel::Syslog(_) => "syslog",
            Channel::Snmp(_) => "snmp",
            Channel::Broker(_) => "broker",
            Channel::Desk(d) => d.kind,
        }
    }

    /// Does it close what a trigger opened (`Action::Resolve`)?
    pub fn resolves(&self) -> bool {
        matches!(self, Channel::Pagerduty(_) | Channel::Opsgenie(_) | Channel::Alertmanager(_) | Channel::SplunkOncall(_) | Channel::Desk(_))
    }

    /// Does it keep what it opened in the state?
    pub fn stateful(&self) -> bool {
        // PagerDuty and Opsgenie: the open alert is kept, so that `sync
        // acknowledgements` can read its acknowledgement back
        matches!(self, Channel::Alertmanager(_) | Channel::Desk(_) | Channel::Pagerduty(_) | Channel::Opsgenie(_) | Channel::SplunkOncall(_))
    }

    /// Where it delivers, without a secret (a referenced URL shows its
    /// reference, a plain one its scheme and host).
    pub fn target(&self) -> String {
        match self {
            Channel::Smtp(s) => format!("{} → {}:{} ({}{})", s.to.join(", "), s.host(), s.port(), tls_word(s.tls()), if s.via_relay() { ", the local mail relay" } else { "" }),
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
            Channel::GoogleChat(g) => format!("{}{}", shown_url(&g.url), if g.thread { " (a thread per alert)" } else { "" }),
            Channel::Rocketchat(r) => format!("{}{}", r.channel.as_deref().map(|c| format!("{c} ")).unwrap_or_default(), shown_url(&r.url)),
            Channel::Discord(d) => shown_url(&d.url),
            Channel::Telegram(t) => format!("chat {} {}", t.chat_id.word(), shown_url(t.url.as_deref().unwrap_or(TELEGRAM_URL))),
            Channel::SplunkOncall(v) => format!("routing key {} {}", v.routing_key, shown_url(v.url.as_deref().unwrap_or(SPLUNK_ONCALL_URL))),
            Channel::SplunkHec(h) => format!("hec {}{}", shown_url(&h.url), h.index.as_deref().map(|i| format!(" index {i}")).unwrap_or_default()),
            Channel::Syslog(s) => format!("{} {} ({})", transport_word(s.transport), s.address, if s.format == SyslogFormat::Cef { "cef" } else { "rfc5424" }),
            Channel::Snmp(s) => format!("{} {} {}{}", if s.version == SnmpVersion::V3 { "v3" } else { "v2c" }, if s.inform { "inform" } else { "trap" }, s.address, if s.priv_password.is_some() { " (encrypted)" } else { "" }),
            Channel::Broker(b) => format!("bus {} of the workflow engine", b.bus()),
            Channel::Desk(d) => d.to.as_ref().map(|t| t.target()).unwrap_or_else(|| "not installed: ntfr.enterprise".into()),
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
                if s.via_relay() && s.username.is_some() {
                    out.push("the local mail relay takes no login — name the `host` a login is for, or leave username and password out".into());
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
            Channel::GoogleChat(_) | Channel::Rocketchat(_) | Channel::Discord(_) => {}
            Channel::Telegram(t) => {
                secret(&mut out, "bot_token", Some(&t.bot_token));
                if let ChatId::Name(n) = &t.chat_id {
                    if !(n.starts_with('@') || n.trim_start_matches('-').parse::<i64>().is_ok()) {
                        out.push(format!("chat_id `{n}`: a chat number (`-1001234567890`) or a public `@channelname`"));
                    }
                }
            }
            Channel::SplunkOncall(v) => {
                secret(&mut out, "api_key", Some(&v.api_key));
                secret(&mut out, "api_id", v.api_id.as_ref());
                secret(&mut out, "api_token", v.api_token.as_ref());
                if v.routing_key.trim().is_empty() || v.routing_key.contains('/') {
                    out.push(format!("routing_key `{}`: the routing key of an escalation policy (no `/`)", v.routing_key));
                }
            }
            Channel::SplunkHec(h) => secret(&mut out, "token", Some(&h.token)),
            Channel::Matrix(m) => {
                secret(&mut out, "access_token", Some(&m.access_token));
                if !(m.room.starts_with('!') || m.room.starts_with('#')) || !m.room.contains(':') {
                    out.push(format!("room `{}`: a room id `!id:server` or an alias `#name:server`", m.room));
                }
            }
            Channel::Pagerduty(p) => {
                secret(&mut out, "routing_key", Some(&p.routing_key));
                secret(&mut out, "api_token", p.api_token.as_ref());
            }
            Channel::Opsgenie(o) => {
                secret(&mut out, "api_key", Some(&o.api_key));
                secret(&mut out, "api_token", o.api_token.as_ref());
                if o.flavor != OpsFlavor::Jsm && (o.cloud_id.is_some() || o.api_user.is_some() || o.api_token.is_some() || o.api_url.is_some()) {
                    out.push("cloud_id, api_user, api_token, api_url: the way back of flavor = \"jsm\" only (Opsgenie reads back with api_key)".into());
                }
            }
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
            Channel::Snmp(s) => {
                secret(&mut out, "community", s.community.as_ref());
                secret(&mut out, "auth_password", s.auth_password.as_ref());
                secret(&mut out, "priv_password", s.priv_password.as_ref());
                out.extend(crate::snmp::problems(s));
            }
            Channel::Broker(b) => out.extend(b.problems()),
            Channel::Desk(d) => out.extend(d.to.iter().flat_map(|t| t.problems())),
        }
        if let Channel::Alertmanager(a) = self {
            secret(&mut out, "token", a.token.as_ref());
            secret(&mut out, "password", a.password.as_ref());
        }
        if let Channel::Gotify(g) = self {
            secret(&mut out, "token", Some(&g.token));
        }
        out
    }

    /// Advice that refuses nothing.
    pub fn notes(&self) -> Vec<String> {
        if let Channel::Desk(d) = self {
            return d.there().err().into_iter().collect();
        }
        // Opsgenie's end of support (2027-04-05): its alerts live on in Jira Service Management
        if let Channel::Opsgenie(o) = self {
            if o.flavor == OpsFlavor::Opsgenie {
                return vec![OPSGENIE_END.into()];
            }
        }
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

pub fn shown_url(u: &str) -> String {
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
        Channel::GoogleChat(g) => crate::chat::google_chat(g, ev),
        Channel::Rocketchat(r) => crate::chat::rocketchat(r, ev),
        Channel::Discord(d) => crate::chat::discord(d, ev),
        Channel::Telegram(t) => crate::chat::telegram(t, ev),
        Channel::SplunkOncall(v) => crate::oncall::splunk_oncall(v, ev),
        Channel::SplunkHec(h) => crate::chat::splunk_hec(h, ev),
        Channel::Syslog(s) => crate::syslog::send(s, ev),
        Channel::Snmp(s) => crate::snmp::send(s, ev),
        Channel::Broker(b) => crate::broker::send(b, ev),
        Channel::Desk(d) => d.there()?.send(name, ev, st),
    }
}

/// A referenced value resolved (`Ok(None)` when it is not set).
pub fn opt(v: &Option<String>) -> Result<Option<String>, String> {
    v.as_deref().map(resolve).transpose()
}

#[cfg(test)]
mod tests {
    use crate::Config;

    #[test]
    fn an_smtp_channel_without_a_host_submits_to_the_local_relay() {
        let c = Config::parse("[channel.m]\nkind = \"smtp\"\nfrom = \"ao@x.org\"\nto = [\"ops@x.org\"]\n").unwrap();
        let crate::Channel::Smtp(m) = &c.channel["m"] else { panic!("not smtp") };
        assert!(m.via_relay());
        assert_eq!((m.host(), m.port(), m.tls()), (super::RELAY_HOST, super::RELAY_PORT, super::Tls::None));
        assert!(c.channel["m"].target().contains("127.0.0.1:2525 (no tls, the local mail relay)"), "{}", c.channel["m"].target());
        // a named host keeps its own defaults
        let c = Config::parse("[channel.m]\nkind = \"smtp\"\nhost = \"smtp.example.org\"\nfrom = \"ao@x.org\"\nto = [\"ops@x.org\"]\n").unwrap();
        let crate::Channel::Smtp(m) = &c.channel["m"] else { panic!("not smtp") };
        assert_eq!((m.host(), m.port(), m.tls()), ("smtp.example.org", 587, super::Tls::Starttls));
        // the relay takes no login
        let e = Config::parse("[channel.m]\nkind = \"smtp\"\nfrom = \"ao@x.org\"\nto = [\"ops@x.org\"]\nusername = \"u\"\npassword = \"env:P\"\n").unwrap_err();
        assert!(e.contains("the local mail relay takes no login"), "{e}");
    }

    #[test]
    fn every_kind_reads_and_says_what_is_missing() {
        let e = Config::parse("[channel.t]\nkind = \"twilio\"\naccount_sid = \"AC1\"\nauth_token = \"env:T\"\nto = [\"+491\"]\n").unwrap_err();
        assert!(e.contains("`from` (a sending number) or `messaging_service_sid` is missing"), "{e}");
        let e = Config::parse("[channel.p]\nkind = \"pagerduty\"\n").unwrap_err();
        assert!(e.contains("missing field `routing_key`"), "{e}");
        let e = Config::parse("[channel.m]\nkind = \"matrix\"\nhomeserver = \"http://h\"\nroom = \"ops\"\naccess_token = \"env:M\"\n").unwrap_err();
        assert!(e.contains("room `ops`"), "{e}");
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
        // Opsgenie's end of support: said of flavor opsgenie (also the default), not of jsm
        let og = Config::parse("[channel.og]\nkind = \"opsgenie\"\napi_key = \"env:K\"\n[channel.jsm]\nkind = \"opsgenie\"\nflavor = \"jsm\"\napi_key = \"env:K\"\n").unwrap();
        assert!(og.channel["og"].notes()[0].contains("2027-04-05") && og.channel["jsm"].notes().is_empty());
    }

    #[test]
    fn the_newer_kinds_read_and_say_what_is_missing() {
        let ok = Config::parse(
            r##"
[channel.gc]
kind = "google-chat"
url = "env:AO_GC_URL"
thread = true
[channel.rc]
kind = "rocketchat"
url = "https://chat.example.com/hooks/a/b"
channel = "#ops"
[channel.dc]
kind = "discord"
url = "env:AO_DC_URL"
[channel.tg]
kind = "telegram"
bot_token = "env:AO_TG_TOKEN"
chat_id = -1001234567890
[channel.tg2]
kind = "telegram"
bot_token = "env:AO_TG_TOKEN"
chat_id = "@aoalerts"
[channel.vo]
kind = "victorops"
api_key = "env:AO_VO_KEY"
routing_key = "ops"
[channel.hec]
kind = "splunk-hec"
url = "https://splunk.example.com:8088"
token = "env:AO_HEC_TOKEN"
index = "ao"
"##,
        )
        .unwrap();
        let kinds: Vec<&str> = ["gc", "rc", "dc", "tg", "vo", "hec"].iter().map(|n| ok.channel[*n].kind()).collect();
        assert_eq!(kinds, ["google-chat", "rocketchat", "discord", "telegram", "splunk-oncall", "splunk-hec"]);
        assert_eq!(ok.channel["tg"].target(), "chat -1001234567890 https://api.telegram.org/…");
        assert_eq!(ok.channel["tg2"].target(), "chat @aoalerts https://api.telegram.org/…");
        assert_eq!(ok.channel["vo"].target(), "routing key ops https://alert.victorops.com/…");
        assert_eq!(ok.channel["hec"].target(), "hec https://splunk.example.com:8088/… index ao");
        assert_eq!(ok.channel["rc"].target(), "#ops https://chat.example.com/…");
        assert!(ok.channel["vo"].resolves() && !ok.channel["hec"].resolves());
        let e = Config::parse("[channel.t]\nkind = \"telegram\"\nbot_token = \"123:abc\"\nchat_id = \"ops\"\n").unwrap_err();
        assert!(e.contains("bot_token is a secret") && e.contains("chat_id `ops`"), "{e}");
        let e = Config::parse("[channel.h]\nkind = \"splunk-hec\"\nurl = \"http://h\"\ntoken = \"plain\"\n").unwrap_err();
        assert!(e.contains("token is a secret"), "{e}");
        let e = Config::parse("[channel.v]\nkind = \"splunk-oncall\"\napi_key = \"env:K\"\nrouting_key = \"a/b\"\n").unwrap_err();
        assert!(e.contains("routing_key `a/b`"), "{e}");
    }
}
