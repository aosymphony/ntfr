//! # ao-notify — THE SHARED NOTIFIER OF FAMILY `ao`
//!
//! User decision C1 (2026-10-30, gap round): "use ao" — one notifier, owned
//! by the platform family; the families that must tell a person something
//! (wfen's failed runs, SLA breaches and held runs; moni's problems; mftr,
//! ctpl and svif later) hand it an [`Event`] instead of owning channels.
//!
//! ## Channels
//!
//! | kind | transport | payload |
//! |---|---|---|
//! | `smtp` | SMTP (plain, STARTTLS or implicit TLS; AUTH PLAIN) | a text mail |
//! | `webhook` | HTTP POST | the event as JSON ([`Event::to_json`]) |
//! | `chat` | HTTP POST to an incoming webhook | typed per `flavor`: `slack`, `mattermost` (`{"text": …}`), `teams` (an Adaptive Card message) |
//! | `pagerduty` | HTTP POST to the Events API v2 | a `trigger` alert; `routing_key` by reference |
//!
//! ## Configuration
//!
//! `$AO_HOME/config/ao/notify.toml` (`AO_NOTIFY_CONFIG` names another file)
//! — never the account's `~/.config` (fleet rule 2026-10-19):
//!
//! ```toml
//! [channel.ops-mail]
//! kind = "smtp"
//! host = "mail.example.com"
//! port = 587
//! tls = "starttls"                  # none | starttls | tls
//! from = "ao@example.com"
//! to = ["ops@example.com"]
//! username = "ao"
//! password = "file:$AO_HOME/config/ao/smtp.secret"   # by REFERENCE
//!
//! [channel.ops-hook]
//! kind = "webhook"
//! url = "https://hooks.example.com/ao"
//! token = "env:AO_NOTIFY_HOOK_TOKEN"                   # sent as a Bearer token
//!
//! [channel.ops-chat]
//! kind = "chat"
//! flavor = "slack"                  # slack | mattermost | teams
//! url = "env:AO_NOTIFY_SLACK_URL"   # an incoming-webhook URL is a secret too
//!
//! [[route]]
//! events = ["wfen.run.failed", "wfen.sla.*"]
//! min_severity = "warning"
//! channels = ["ops-mail", "ops-chat"]
//! ```
//!
//! SECRETS BY REFERENCE: a password or token is `env:NAME` or `file:PATH`
//! (`$AO_HOME` / `$AO_DATA` expand); a plain value there is refused when the
//! configuration is read. A URL may be written plainly or by reference.
//!
//! An estate without the file has no channels: [`notify`] delivers nothing
//! and says so — a notification is never a reason for a run to fail.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;
use serde_json::{json, Value};

mod smtp;

pub use smtp::send as send_mail;

// ── the event ──────────────────────────────────────────────────────────

/// How urgent a notification is. Routes filter on it (`min_severity`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    #[default]
    Info,
    #[serde(alias = "warn")]
    Warning,
    Error,
    Critical,
}

impl Severity {
    pub fn word(self) -> &'static str {
        match self {
            Severity::Info => "info",
            Severity::Warning => "warning",
            Severity::Error => "error",
            Severity::Critical => "critical",
        }
    }
    /// `info | warning (warn) | error | critical`
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "info" | "i" => Ok(Severity::Info),
            "warning" | "warn" | "w" => Ok(Severity::Warning),
            "error" | "e" => Ok(Severity::Error),
            "critical" | "crit" | "c" => Ok(Severity::Critical),
            o => Err(format!("severity `{o}`: info | warning | error | critical")),
        }
    }
}

/// One thing worth telling somebody: `<source>.<kind>` names it
/// (`wfen.run.failed`, `wfen.sla.breached`, `moni.problem.opened`).
#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    /// the family it comes from (`wfen`)
    pub source: String,
    /// what happened (`run.failed`)
    pub kind: String,
    pub severity: Severity,
    /// one line — a mail's subject, a chat message's head
    pub title: String,
    /// the body (may be empty)
    pub text: String,
    /// named facts (`run`, `card`, `step`, …), in order
    pub fields: BTreeMap<String, String>,
    /// where to look (a GUI link)
    pub link: Option<String>,
    /// RFC 3339 UTC
    pub at: String,
    /// the host that raised it
    pub host: String,
}

impl Event {
    pub fn new(source: &str, kind: &str, severity: Severity, title: &str) -> Self {
        Event {
            source: source.to_string(),
            kind: kind.to_string(),
            severity,
            title: title.to_string(),
            text: String::new(),
            fields: BTreeMap::new(),
            link: None,
            at: now_rfc3339(),
            host: hostname(),
        }
    }
    pub fn text(mut self, t: &str) -> Self {
        self.text = t.to_string();
        self
    }
    pub fn field(mut self, k: &str, v: &str) -> Self {
        if !v.is_empty() {
            self.fields.insert(k.to_string(), v.to_string());
        }
        self
    }
    pub fn link(mut self, l: &str) -> Self {
        self.link = Some(l.to_string()).filter(|l| !l.is_empty());
        self
    }
    /// `<source>.<kind>`
    pub fn name(&self) -> String {
        format!("{}.{}", self.source, self.kind)
    }
    /// The webhook payload.
    pub fn to_json(&self) -> Value {
        json!({
            "event": self.name(),
            "source": self.source,
            "kind": self.kind,
            "severity": self.severity.word(),
            "title": self.title,
            "text": self.text,
            "fields": self.fields,
            "link": self.link,
            "at": self.at,
            "host": self.host,
        })
    }
    /// The plain text a mail or a chat line carries.
    pub fn body(&self) -> String {
        let mut b = String::new();
        if !self.text.is_empty() {
            b.push_str(&self.text);
            b.push_str("\n\n");
        }
        for (k, v) in &self.fields {
            b.push_str(&format!("{k}: {v}\n"));
        }
        b.push_str(&format!("event: {}\nseverity: {}\nhost: {}\nat: {}\n", self.name(), self.severity.word(), self.host, self.at));
        if let Some(l) = &self.link {
            b.push_str(&format!("link: {l}\n"));
        }
        b
    }
}

// ── the configuration ──────────────────────────────────────────────────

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

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Webhook {
    /// plain or a reference
    pub url: String,
    /// a REFERENCE; sent as `Authorization: Bearer …`
    #[serde(default)]
    pub token: Option<String>,
    /// extra headers (plain values — a secret goes in `token`)
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
}

/// The chat products whose incoming webhooks take the payload.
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

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Chat {
    pub flavor: Flavor,
    /// the incoming-webhook URL, plain or a reference
    pub url: String,
    /// Slack / Mattermost: post as this name
    #[serde(default)]
    pub username: Option<String>,
    /// Slack / Mattermost: to this channel (when the webhook allows it)
    #[serde(default)]
    pub channel: Option<String>,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
}

/// PagerDuty's Events API v2: the event becomes an alert (trigger), its
/// routing key a secret by reference.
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
}

pub const PAGERDUTY_URL: &str = "https://events.pagerduty.com/v2/enqueue";

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Channel {
    Smtp(Smtp),
    Webhook(Webhook),
    Chat(Chat),
    Pagerduty(Pagerduty),
}

impl Channel {
    pub fn kind(&self) -> &'static str {
        match self {
            Channel::Smtp(_) => "smtp",
            Channel::Webhook(_) => "webhook",
            Channel::Chat(_) => "chat",
            Channel::Pagerduty(_) => "pagerduty",
        }
    }
    /// Where it delivers, without a secret (a referenced URL shows its
    /// reference, a plain one its scheme and host).
    pub fn target(&self) -> String {
        match self {
            Channel::Smtp(s) => format!("{} → {}:{} ({})", s.to.join(", "), s.host, s.port(), tls_word(s.tls)),
            Channel::Webhook(w) => shown_url(&w.url),
            Channel::Chat(c) => format!("{} {}", c.flavor.word(), shown_url(&c.url)),
            Channel::Pagerduty(p) => format!("events v2 {}", shown_url(p.url.as_deref().unwrap_or(PAGERDUTY_URL))),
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

fn shown_url(u: &str) -> String {
    if is_reference(u) {
        return u.to_string();
    }
    // scheme://host[:port] only: a path may carry the webhook's token
    match u.split_once("://") {
        Some((s, rest)) => format!("{s}://{}/…", rest.split('/').next().unwrap_or_default()),
        None => u.to_string(),
    }
}

/// Which events go to which channels.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Route {
    /// event names: exact (`wfen.run.failed`), a prefix (`wfen.sla.*`,
    /// `wfen.*`) or everything (`*`)
    pub events: Vec<String>,
    #[serde(default)]
    pub min_severity: Severity,
    pub channels: Vec<String>,
}

impl Route {
    pub fn matches(&self, ev: &Event) -> bool {
        ev.severity >= self.min_severity && self.events.iter().any(|p| pattern_matches(p, &ev.name()))
    }
}

/// `*`, `prefix.*` or the exact name.
pub fn pattern_matches(pattern: &str, name: &str) -> bool {
    let p = pattern.trim();
    if p == "*" {
        return true;
    }
    match p.strip_suffix('*') {
        Some(prefix) => name.starts_with(prefix),
        None => p == name,
    }
}

/// The notifier's configuration (`notify.toml`).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default)]
    pub channel: BTreeMap<String, Channel>,
    #[serde(default)]
    pub route: Vec<Route>,
    /// the file it was read from
    #[serde(skip)]
    pub path: Option<PathBuf>,
}

/// `$AO_HOME` (default `/appl/ao`).
pub fn ao_home() -> PathBuf {
    PathBuf::from(std::env::var("AO_HOME").ok().filter(|h| !h.is_empty()).unwrap_or_else(|| "/appl/ao".into()))
}

/// The configuration file: `AO_NOTIFY_CONFIG`, else
/// `$AO_HOME/config/ao/notify.toml`.
pub fn config_path() -> PathBuf {
    match std::env::var("AO_NOTIFY_CONFIG").ok().filter(|p| !p.is_empty()) {
        Some(p) => PathBuf::from(expand(&p)),
        None => ao_home().join("config").join("ao").join("notify.toml"),
    }
}

impl Config {
    /// Parse and check (a plain secret, a route to no channel: refused).
    pub fn parse(text: &str) -> Result<Self, String> {
        let c: Config = toml::from_str(text).map_err(|e| e.to_string())?;
        let problems = c.problems();
        if !problems.is_empty() {
            return Err(problems.join("; "));
        }
        Ok(c)
    }

    /// Parse WITHOUT the check — to show what is wrong ([`Config::problems`]).
    pub fn parse_unchecked(text: &str) -> Result<Self, String> {
        toml::from_str(text).map_err(|e| e.to_string())
    }

    /// Read `path`; `Ok(None)` when there is no file (no channels).
    pub fn read(path: &Path) -> Result<Option<Self>, String> {
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(format!("{}: {e}", path.display())),
        };
        let mut c = Self::parse(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        c.path = Some(path.to_path_buf());
        Ok(Some(c))
    }

    /// The estate's configuration ([`config_path`]).
    pub fn load() -> Result<Option<Self>, String> {
        Self::read(&config_path())
    }

    /// What is wrong with it.
    pub fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        let secret = |ch: &str, key: &str, v: &Option<String>, out: &mut Vec<String>| {
            if let Some(v) = v {
                if !is_reference(v) {
                    out.push(format!("channel {ch}: {key} is a secret — give it by reference (env:NAME or file:PATH), never in plain configuration"));
                }
            }
        };
        for (name, c) in &self.channel {
            match c {
                Channel::Smtp(s) => {
                    secret(name, "password", &s.password, &mut out);
                    if s.to.is_empty() {
                        out.push(format!("channel {name}: `to` names nobody"));
                    }
                    if s.password.is_some() && s.username.is_none() {
                        out.push(format!("channel {name}: a password without a username"));
                    }
                }
                Channel::Webhook(w) => {
                    secret(name, "token", &w.token, &mut out);
                    if w.headers.keys().any(|h| h.eq_ignore_ascii_case("authorization")) {
                        out.push(format!("channel {name}: an Authorization header is a secret — use `token` (by reference)"));
                    }
                }
                Channel::Chat(_) => {}
                Channel::Pagerduty(p) => secret(name, "routing_key", &Some(p.routing_key.clone()), &mut out),
            }
        }
        for (i, r) in self.route.iter().enumerate() {
            for ch in &r.channels {
                if !self.channel.contains_key(ch) {
                    out.push(format!("route {}: no channel `{ch}`", i + 1));
                }
            }
            if r.events.is_empty() {
                out.push(format!("route {}: names no events", i + 1));
            }
        }
        out
    }

    /// The channels the routes send `ev` to (each once, in route order).
    pub fn route_of(&self, ev: &Event) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for r in self.route.iter().filter(|r| r.matches(ev)) {
            for c in &r.channels {
                if !out.contains(c) {
                    out.push(c.clone());
                }
            }
        }
        out
    }

    /// Deliver `ev` to the named channels (an unknown one is a failed
    /// delivery).
    pub fn deliver(&self, ev: &Event, channels: &[String]) -> Vec<Delivery> {
        channels
            .iter()
            .map(|name| match self.channel.get(name) {
                Some(c) => Delivery::of(name, c.kind(), send(c, ev)),
                None => Delivery { channel: name.clone(), kind: "?".into(), ok: false, detail: format!("no channel `{name}`") },
            })
            .collect()
    }

    /// Deliver `ev` where the routes say.
    pub fn notify(&self, ev: &Event) -> Vec<Delivery> {
        self.deliver(ev, &self.route_of(ev))
    }
}

/// How one delivery went.
#[derive(Debug, Clone, PartialEq)]
pub struct Delivery {
    pub channel: String,
    pub kind: String,
    pub ok: bool,
    /// what the far end said, or why it failed
    pub detail: String,
}

impl Delivery {
    fn of(name: &str, kind: &str, r: Result<String, String>) -> Self {
        match r {
            Ok(d) => Delivery { channel: name.into(), kind: kind.into(), ok: true, detail: d },
            Err(e) => Delivery { channel: name.into(), kind: kind.into(), ok: false, detail: e },
        }
    }
}

/// THE ONE CALL a family makes: the estate's configuration, the routes,
/// every delivery. No configuration = nothing delivered (`Ok(vec![])`); a
/// broken one is the `Err`. Never panics, never fails the caller's work.
pub fn notify(ev: &Event) -> Result<Vec<Delivery>, String> {
    match Config::load()? {
        Some(c) => Ok(c.notify(ev)),
        None => Ok(Vec::new()),
    }
}

/// [`notify`], said in one line for a caller's log: `None` when nothing
/// was routed.
pub fn notify_summary(ev: &Event) -> Option<String> {
    match notify(ev) {
        Ok(d) if d.is_empty() => None,
        Ok(d) => Some(
            d.iter()
                .map(|d| if d.ok { format!("{} ok", d.channel) } else { format!("{} FAILED ({})", d.channel, d.detail) })
                .collect::<Vec<_>>()
                .join(", "),
        ),
        Err(e) => Some(format!("notify configuration: {e}")),
    }
}

// ── secrets ────────────────────────────────────────────────────────────

/// `env:NAME` or `file:PATH`?
pub fn is_reference(v: &str) -> bool {
    v.starts_with("env:") || v.starts_with("file:")
}

/// `$AO_HOME`, `$AO_DATA` and `${…}` of the environment.
fn expand(s: &str) -> String {
    let value = |name: &str| -> String {
        match name {
            "AO_HOME" => ao_home().display().to_string(),
            _ => std::env::var(name).unwrap_or_default(),
        }
    };
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('$') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        if let Some(inner) = after.strip_prefix('{') {
            if let Some(end) = inner.find('}') {
                out.push_str(&value(&inner[..end]));
                rest = &inner[end + 1..];
                continue;
            }
        }
        let n = after.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(after.len());
        if n == 0 {
            out.push('$');
        } else {
            out.push_str(&value(&after[..n]));
        }
        rest = &after[n..];
    }
    out.push_str(rest);
    out
}

/// A value that may be a reference: the reference resolved, a plain value
/// as it is.
pub fn resolve(v: &str) -> Result<String, String> {
    if let Some(name) = v.strip_prefix("env:") {
        return std::env::var(name).map_err(|_| format!("{v}: the environment has no {name}"));
    }
    if let Some(p) = v.strip_prefix("file:") {
        let p = expand(p);
        return std::fs::read_to_string(&p).map(|t| t.trim_end_matches(['\n', '\r']).to_string()).map_err(|e| format!("{v}: {p}: {e}"));
    }
    Ok(v.to_string())
}

// ── the transports ─────────────────────────────────────────────────────

const TIMEOUT: Duration = Duration::from_secs(10);

fn timeout(secs: Option<u64>) -> Duration {
    secs.map(Duration::from_secs).unwrap_or(TIMEOUT)
}

/// Send `ev` through one channel: `Ok(what the far end said)`.
pub fn send(c: &Channel, ev: &Event) -> Result<String, String> {
    match c {
        Channel::Smtp(s) => smtp::send(s, ev),
        Channel::Webhook(w) => {
            let url = resolve(&w.url)?;
            let mut headers: Vec<(String, String)> = w.headers.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
            if let Some(t) = &w.token {
                headers.push(("Authorization".into(), format!("Bearer {}", resolve(t)?)));
            }
            post_json(&url, &headers, &ev.to_json(), timeout(w.timeout_secs))
        }
        Channel::Chat(ch) => {
            let url = resolve(&ch.url)?;
            post_json(&url, &[], &chat_payload(ch, ev), timeout(ch.timeout_secs))
        }
        Channel::Pagerduty(p) => {
            let key = resolve(&p.routing_key)?;
            let url = resolve(p.url.as_deref().unwrap_or(PAGERDUTY_URL))?;
            post_json(&url, &[], &pagerduty_payload(&key, ev), timeout(p.timeout_secs))
        }
    }
}

/// The Events API v2 trigger: severity in PagerDuty's words, the event's
/// facts as custom details, one alert per event name and run (dedup key).
pub fn pagerduty_payload(routing_key: &str, ev: &Event) -> Value {
    let severity = match ev.severity {
        Severity::Info => "info",
        Severity::Warning => "warning",
        Severity::Error => "error",
        Severity::Critical => "critical",
    };
    let dedup = format!("{}:{}", ev.name(), ev.fields.get("run").or_else(|| ev.fields.get("sla")).or_else(|| ev.fields.get("asset")).cloned().unwrap_or_default());
    let mut v = json!({
        "routing_key": routing_key,
        "event_action": "trigger",
        "dedup_key": dedup,
        "payload": {
            "summary": ev.title, "source": ev.host, "severity": severity, "component": ev.source,
            "class": ev.kind, "timestamp": ev.at, "custom_details": { "text": ev.text, "fields": ev.fields },
        },
    });
    if let Some(l) = &ev.link {
        v["links"] = json!([{ "href": l, "text": "AO" }]);
    }
    v
}

/// POST a JSON body; a 2xx answer is a delivery.
pub fn post_json(url: &str, headers: &[(String, String)], body: &Value, t: Duration) -> Result<String, String> {
    let agent = ureq::AgentBuilder::new().timeout(t).build();
    let mut req = agent.post(url).set("Content-Type", "application/json");
    for (k, v) in headers {
        req = req.set(k, v);
    }
    match req.send_string(&body.to_string()) {
        Ok(r) => Ok(format!("http {}", r.status())),
        Err(ureq::Error::Status(code, _)) => Err(format!("http {code}")),
        Err(e) => Err(e.to_string()),
    }
}

/// The chat product's incoming-webhook payload.
pub fn chat_payload(ch: &Chat, ev: &Event) -> Value {
    let head = format!("[{}] {}", ev.severity.word().to_ascii_uppercase(), ev.title);
    match ch.flavor {
        Flavor::Slack | Flavor::Mattermost => {
            let mut v = json!({ "text": format!("*{head}*\n{}", ev.body()) });
            if let Some(u) = &ch.username {
                v["username"] = json!(u);
            }
            if let Some(c) = &ch.channel {
                v["channel"] = json!(c);
            }
            v
        }
        // Teams: a workflow's "post to a channel when a webhook request is
        // received" takes a message with an Adaptive Card attachment
        Flavor::Teams => {
            let facts: Vec<Value> = ev
                .fields
                .iter()
                .map(|(k, v)| json!({ "title": k, "value": v }))
                .chain([json!({ "title": "event", "value": ev.name() }), json!({ "title": "host", "value": ev.host }), json!({ "title": "at", "value": ev.at })])
                .collect();
            let mut body = vec![json!({ "type": "TextBlock", "size": "Medium", "weight": "Bolder", "text": head, "wrap": true })];
            if !ev.text.is_empty() {
                body.push(json!({ "type": "TextBlock", "text": ev.text, "wrap": true }));
            }
            body.push(json!({ "type": "FactSet", "facts": facts }));
            let mut card = json!({
                "$schema": "http://adaptivecards.io/schemas/adaptive-card.json",
                "type": "AdaptiveCard", "version": "1.4", "body": body,
            });
            if let Some(l) = &ev.link {
                card["actions"] = json!([{ "type": "Action.OpenUrl", "title": "Open", "url": l }]);
            }
            json!({ "type": "message", "attachments": [{ "contentType": "application/vnd.microsoft.card.adaptive", "content": card }] })
        }
    }
}

// ── small helpers ──────────────────────────────────────────────────────

fn hostname() -> String {
    std::env::var("AO_NODE")
        .ok()
        .filter(|n| !n.is_empty())
        .or_else(|| std::fs::read_to_string("/proc/sys/kernel/hostname").ok())
        .map(|h| h.trim().to_string())
        .unwrap_or_else(|| "localhost".into())
}

/// Now, RFC 3339 UTC (no clock crate).
pub fn now_rfc3339() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let days = secs / 86400;
    let (h, m, s) = ((secs % 86400) / 3600, (secs % 3600) / 60, secs % 60);
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mth = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if mth <= 2 { y + 1 } else { y };
    format!("{y:04}-{mth:02}-{d:02}T{h:02}:{m:02}:{s:02}Z")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;

    fn ev() -> Event {
        Event::new("wfen", "run.failed", Severity::Error, "run r1 failed").text("step b exited 3").field("run", "r1").field("card", "nightly")
    }

    #[test]
    fn routes_match_by_name_prefix_and_severity() {
        let c = Config::parse(
            r#"
[channel.a]
kind = "webhook"
url = "http://127.0.0.1:1/x"
[channel.b]
kind = "chat"
flavor = "slack"
url = "env:NOPE"
[[route]]
events = ["wfen.run.*"]
channels = ["a"]
[[route]]
events = ["*"]
min_severity = "critical"
channels = ["b", "a"]
"#,
        )
        .unwrap();
        assert_eq!(c.route_of(&ev()), vec!["a"]);
        let mut crit = ev();
        crit.severity = Severity::Critical;
        assert_eq!(c.route_of(&crit), vec!["a", "b"]);
        let other = Event::new("moni", "problem.opened", Severity::Warning, "x");
        assert!(c.route_of(&other).is_empty());
        assert!(pattern_matches("wfen.sla.*", "wfen.sla.breached"));
        assert!(!pattern_matches("wfen.sla.breached", "wfen.sla.at-risk"));
    }

    #[test]
    fn plain_secrets_and_dangling_routes_are_refused() {
        let e = Config::parse("[channel.m]\nkind = \"smtp\"\nhost = \"h\"\nfrom = \"a@b\"\nto = [\"c@d\"]\nusername = \"u\"\npassword = \"hunter2\"\n").unwrap_err();
        assert!(e.contains("by reference"), "{e}");
        let e = Config::parse("[channel.w]\nkind = \"webhook\"\nurl = \"http://x\"\ntoken = \"abc\"\n").unwrap_err();
        assert!(e.contains("token is a secret"), "{e}");
        let e = Config::parse("[[route]]\nevents = [\"*\"]\nchannels = [\"gone\"]\n").unwrap_err();
        assert!(e.contains("no channel `gone`"), "{e}");
        let e = Config::parse("[channel.w]\nkind = \"pager\"\nurl = \"x\"\n").unwrap_err();
        assert!(e.contains("pager"), "{e}");
        assert!(Config::parse("[channel.w]\nkind = \"webhook\"\nurl = \"http://x\"\ntoken = \"env:T\"\n").is_ok());
    }

    #[test]
    fn references_resolve_from_env_and_file() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("s");
        std::fs::write(&f, "s3cret\n").unwrap();
        assert_eq!(resolve(&format!("file:{}", f.display())).unwrap(), "s3cret");
        std::env::set_var("AO_NOTIFY_TEST_REF", "v");
        assert_eq!(resolve("env:AO_NOTIFY_TEST_REF").unwrap(), "v");
        assert!(resolve("env:AO_NOTIFY_TEST_NOT_SET_EVER").is_err());
        assert_eq!(resolve("http://plain").unwrap(), "http://plain");
    }

    #[test]
    fn a_missing_file_is_no_channels() {
        assert!(Config::read(Path::new("/nonexistent/notify.toml")).unwrap().is_none());
    }

    #[test]
    fn chat_payloads_are_typed_per_flavor() {
        let ch = |f| Chat { flavor: f, url: "x".into(), username: Some("AO".into()), channel: None, timeout_secs: None };
        let s = chat_payload(&ch(Flavor::Slack), &ev());
        assert!(s["text"].as_str().unwrap().starts_with("*[ERROR] run r1 failed*"));
        assert_eq!(s["username"], "AO");
        let t = chat_payload(&ch(Flavor::Teams), &ev());
        assert_eq!(t["type"], "message");
        assert_eq!(t["attachments"][0]["contentType"], "application/vnd.microsoft.card.adaptive");
        let facts = &t["attachments"][0]["content"]["body"][2]["facts"];
        assert!(facts.as_array().unwrap().iter().any(|f| f["title"] == "run" && f["value"] == "r1"));
    }

    /// A one-shot HTTP receiver: the request body it got.
    fn receiver() -> (String, std::thread::JoinHandle<(String, String)>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/hook", l.local_addr().unwrap());
        let h = std::thread::spawn(move || {
            let (s, _) = l.accept().unwrap();
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut head = String::new();
            let mut len = 0usize;
            loop {
                let mut line = String::new();
                r.read_line(&mut line).unwrap();
                if line.to_ascii_lowercase().starts_with("content-length:") {
                    len = line[15..].trim().parse().unwrap();
                }
                head.push_str(&line);
                if line == "\r\n" {
                    break;
                }
            }
            let mut body = vec![0u8; len];
            r.read_exact(&mut body).unwrap();
            let mut s = s;
            s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok").unwrap();
            (head, String::from_utf8(body).unwrap())
        });
        (url, h)
    }

    #[test]
    fn a_webhook_posts_the_event_with_its_token() {
        let (url, h) = receiver();
        std::env::set_var("AO_NOTIFY_TEST_TOKEN", "tok");
        let c = Channel::Webhook(Webhook { url, token: Some("env:AO_NOTIFY_TEST_TOKEN".into()), headers: BTreeMap::new(), timeout_secs: Some(5) });
        assert_eq!(send(&c, &ev()).unwrap(), "http 200");
        let (head, body) = h.join().unwrap();
        assert!(head.contains("Authorization: Bearer tok") || head.contains("authorization: Bearer tok"), "{head}");
        let v: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v["event"], "wfen.run.failed");
        assert_eq!(v["fields"]["run"], "r1");
    }

    #[test]
    fn an_unreachable_channel_is_a_failed_delivery_not_a_panic() {
        let c = Config::parse("[channel.w]\nkind = \"webhook\"\nurl = \"http://127.0.0.1:1/x\"\ntimeout_secs = 2\n[[route]]\nevents = [\"*\"]\nchannels = [\"w\"]\n").unwrap();
        let d = c.notify(&ev());
        assert_eq!(d.len(), 1);
        assert!(!d[0].ok);
    }

    #[test]
    fn pagerduty_takes_a_trigger_with_a_referenced_key() {
        let e = Config::parse("[channel.p]\nkind = \"pagerduty\"\nrouting_key = \"R0UT1NG\"\n").unwrap_err();
        assert!(e.contains("routing_key is a secret"), "{e}");
        let c = Config::parse("[channel.p]\nkind = \"pagerduty\"\nrouting_key = \"env:PD_KEY\"\n").unwrap();
        assert_eq!(c.channel["p"].target(), "events v2 https://events.pagerduty.com/…");
        let v = pagerduty_payload("k", &ev());
        assert_eq!((v["event_action"].as_str(), v["payload"]["severity"].as_str()), (Some("trigger"), Some("error")));
        assert_eq!(v["dedup_key"], "wfen.run.failed:r1");
    }

    #[test]
    fn urls_are_shown_without_their_path() {
        assert_eq!(shown_url("https://hooks.slack.com/services/T/B/secret"), "https://hooks.slack.com/…");
        assert_eq!(shown_url("env:URL"), "env:URL");
    }
}
