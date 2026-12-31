//! # ntfr-lib — THE SHARED NOTIFIER, family `ntfr`
//!
//! User decision C1 (2026-10-30, gap round): one notifier every family hands
//! its notifications to — first in the platform family (crate `ao-notify`),
//! its own family since the rename round, phase R3 (user 2026-10-31: "yes,
//! take ntfr"; a substrate · service). The families that must tell a person something
//! (wfen's failed runs, SLA breaches and held runs; moni's problems; prot's
//! refused restores and legal holds; mftr's partner errors; ctpl's
//! approvals) hand it an [`Event`] instead of owning channels.
//!
//! ## Configuration (user-approved 2026-10-31)
//!
//! - `$AO_HOME/config/ntfr/notify.toml` (`AO_NOTIFY_CONFIG` names another
//!   file; the notifier never rewrites a file by itself): the CHANNELS (every
//!   destination, secrets by reference), the CALENDARS (business hours) and
//!   the DEFAULT ROUTES of every family (the layer `ao`, the estate's
//!   defaults).
//! - `$AO_HOME/config/<family>/notify.toml`: that family's ROUTES only. They
//!   override the defaults: a route of the same `name` replaces ao's, `off =
//!   true` switches it off, and for an event the most specific layer with a
//!   matching route decides (the Configuration window's layering: global
//!   `ao` < the product the event is for < the family that raised it); a
//!   `forced` ao route applies whatever the families say.
//!
//! A route selects by event, severity, run / command / card name globs and a
//! time window (in or out of a calendar's business hours), and may throttle
//! (at most one message per key per window). See [`routes`].
//!
//! ## Destinations
//!
//! `smtp` · `webhook` (JSON, HMAC-SHA256 signed) · `slack` (Block Kit) ·
//! `teams` (Workflows webhook, Adaptive Card) · `mattermost` · `matrix` ·
//! `google-chat` (cardsV2) · `rocketchat` · `discord` (embed) · `telegram`
//! (Bot API, HTML) · `pagerduty` (Events v2, trigger/resolve) · `opsgenie`
//! (Opsgenie or Jira Service Management alerts, create/close) ·
//! `splunk-oncall` (VictorOps REST endpoint, RECOVERY by entity id) ·
//! `alertmanager` (POST /api/v2/alerts, resolve by `endsAt`) · `twilio` and
//! `sns` (SMS) · `ntfy` · `gotify` · `splunk-hec` (HTTP Event Collector) ·
//! `syslog` (RFC 5424 over UDP, TCP or TLS; CEF payload option) ·
//! `snmp` (SNMPv2c or SNMPv3 trap, SNMPv2c inform) ·
//! `icsf` · `servicenow` · `jira-sm` · `jira` · `bmc` (a ticket per alert in a service
//! desk: the add-on ntfr.enterprise, see [`desk`]).
//! See [`channels`].
//!
//! SECRETS BY REFERENCE: a password, token or key is a reference of the
//! fleet's one grammar (`fndn_prim::secret`): `env:NAME`, `file:PATH`
//! (`$AO_HOME` / `$AO_DATA` expand; mode 0600, no symlink),
//! `vault:<connection>/<path>#<field>`, `credential:<name>` or
//! `safe://<backend>/<path>#<field>` (safe's resolver); a plain value there
//! is refused when the configuration is read.
//!
//! An estate without the file has no channels: [`notify`] delivers nothing
//! and says so — a notification is never a reason for a run to fail.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::{json, Value};

pub mod acklink;
pub mod broker;
pub mod channels;
pub mod contact;
mod chat;
pub mod desk;
pub mod digest;
pub mod http;
pub mod intake;
mod held;
pub mod later;
pub mod log;
mod oncall;
pub mod ackback;
pub mod splunkback;
pub mod standins;
mod push;
pub mod rota;
pub mod renamed_families;
pub mod routes;
pub mod silence;
mod smtp;
pub mod state;
pub mod snmp;
mod syslog;
pub mod template;

pub use channels::{send, send_with, Channel, Chat, Flavor, Pagerduty, Smtp, Tls, Webhook, PAGERDUTY_URL};
pub use chat::chat_payload;
pub use http::post_json;
pub use oncall::pagerduty_payload;
pub use routes::{Calendar, Dispatch, Effective, EffectiveRoute, FamilyRoutes, Route, When};
pub use smtp::{send as send_mail, send_letter, Letter};
pub use state::State;
pub use toml;

// ── the event ──────────────────────────────────────────────────────────

/// How urgent a notification is. Routes filter on it (`min_severity`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Deserialize, serde::Serialize)]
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

/// Raise an alert or end it. A destination with resolve semantics
/// (PagerDuty, Opsgenie, Alertmanager, icsf) closes what the trigger of the
/// same dedup key opened; the others carry the message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Action {
    #[default]
    Trigger,
    Resolve,
}

impl Action {
    pub fn word(self) -> &'static str {
        match self {
            Action::Trigger => "trigger",
            Action::Resolve => "resolve",
        }
    }
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "trigger" | "" => Ok(Action::Trigger),
            "resolve" => Ok(Action::Resolve),
            o => Err(format!("action `{o}`: trigger | resolve")),
        }
    }
}

/// The last segments of an event kind that end what an earlier event of
/// the same stem started (`moni.problem.resolved`, `prot.legal-hold.released`).
pub const RESOLVING: &[&str] = &["resolved", "released", "recovered", "cleared"];

/// The fields that name what an event is about, in order: the first one
/// present is the event's SUBJECT (its dedup key and default throttle key).
pub const SUBJECT_FIELDS: &[&str] = &["run", "sla", "case", "asset", "partner", "transfer", "request", "package", "trigger", "incident", "record"];

/// THE STANDARD EVENTS (user-approved 2026-10-31): kinds a route names
/// without a family (`run.failed` matches `wfen.run.failed`); each with the
/// kinds the families raise for it (`sla.breach` = wfen's `sla.breached`
/// and `sla.missed`). A kind written with its family (`icsf.problem.raised`)
/// is that family's only. A family's own events are routed by their names.
pub const STANDARD_EVENTS: &[(&str, &[&str], &str)] = &[
    ("run.failed", &["run.failed"], "a run ended in failure"),
    ("run.held", &["run.held"], "a run was held by an operator"),
    ("sla.breach", &["sla.breach", "sla.breached", "sla.missed", "icsf.incident.breached"], "an SLA deadline was breached or missed"),
    ("sla.warning", &["sla.warning", "sla.at-risk"], "an SLA deadline is at risk"),
    ("restore.refused", &["restore.refused"], "a restore was refused (malware, an incomplete scan, a legal hold)"),
    ("legal-hold.placed", &["legal-hold.placed"], "a legal hold was placed"),
    ("legal-hold.released", &["legal-hold.released"], "a legal hold was released"),
    ("approval.requested", &["approval.requested"], "a four-eyes approval is waiting for a decision"),
    ("access.refused", &["access.refused"], "a call was refused for missing rights or a missing approval"),
    ("trigger.dead-lettered", &["trigger.dead-lettered"], "a trigger's start was not delivered after its retries (the dead-letter bus holds its event)"),
    // the service desk's records (family icsf)
    ("desk.opened", &["desk.opened", "icsf.incident.opened", "icsf.problem.raised", "icsf.change.drafted", "icsf.request.submitted"], "a service desk record was opened"),
    ("desk.assigned", &["desk.assigned", "icsf.incident.assigned", "icsf.request.assigned", "icsf.incident.escalated", "icsf.request.escalated"], "a service desk record was given to a person or a group"),
    (
        "desk.changed",
        &[
            "desk.changed", "icsf.incident.started", "icsf.incident.reopened", "icsf.problem.investigating", "icsf.problem.known-error", "icsf.change.submitted", "icsf.change.scheduled",
            "icsf.change.started", "icsf.change.failed", "icsf.change.rolled-back", "icsf.request.failed",
        ],
        "a service desk record changed its state",
    ),
    ("desk.commented", &["desk.commented", "icsf.incident.commented", "icsf.problem.commented", "icsf.change.commented", "icsf.request.commented"], "a comment was added to a service desk record"),
    ("desk.asked", &["desk.asked", "icsf.incident.asked", "icsf.request.asked"], "the service desk asks the requester; the SLA clocks stand"),
    ("desk.answered", &["desk.answered", "icsf.incident.answered", "icsf.request.answered"], "the requester answered the service desk"),
    ("desk.resolved", &["desk.resolved", "icsf.incident.resolved", "icsf.problem.resolved", "icsf.change.completed", "icsf.request.fulfilled"], "a service desk record was resolved"),
    ("desk.closed", &["desk.closed", "icsf.incident.closed", "icsf.problem.closed", "icsf.request.cancelled"], "a service desk record was closed"),
    ("desk.approval-asked", &["desk.approval-asked", "icsf.change.approval-asked", "icsf.request.approval-asked"], "a change or a request waits for its approvers"),
    ("desk.approval-decided", &["desk.approval-decided", "icsf.change.approved", "icsf.change.rejected", "icsf.request.approved", "icsf.request.rejected"], "a change or a request was approved or rejected"),
];

/// The families [`STANDARD_EVENTS`] names with their own kinds — as this
/// program names them. An event, a route or a dedup key that carries another
/// name of one of them (a family that was renamed: [`renamed_families`]) is
/// read as this name.
pub const FAMILIES_NAMED_HERE: &[&str] = &["icsf", "icsm", "asim", "asfm", "iclm"];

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
    /// named facts (`run`, `card`, `command`, …)
    pub fields: BTreeMap<String, String>,
    /// where to look (a GUI link)
    pub link: Option<String>,
    /// RFC 3339 UTC
    pub at: String,
    /// the host that raised it
    pub host: String,
    pub action: Action,
    /// the dedup key given by the caller ([`Event::dedup_key`] otherwise)
    pub dedup: Option<String>,
    /// the fields that also IDENTIFY the alert (an Alertmanager label each):
    /// what a trigger and its resolution carry alike (`job`, `source`,
    /// `target`, `phase`) — never a measured value or a run id
    pub labels: Vec<String>,
    /// the caller's id of this MESSAGE, the same at every attempt to send
    /// it: a channel that took it once is not sent it again ([`routes`])
    pub id: Option<String>,
}

impl Event {
    pub fn new(source: &str, kind: &str, severity: Severity, title: &str) -> Self {
        let action = if kind.rsplit('.').next().is_some_and(|l| RESOLVING.contains(&l)) { Action::Resolve } else { Action::Trigger };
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
            action,
            dedup: None,
            labels: Vec::new(),
            id: None,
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
    /// A field that also identifies the alert ([`Event::labels`]); an
    /// empty value is left out.
    pub fn label(mut self, k: &str, v: &str) -> Self {
        if !v.is_empty() {
            self.fields.insert(k.to_string(), v.to_string());
            if !self.labels.iter().any(|l| l == k) {
                self.labels.push(k.to_string());
            }
        }
        self
    }
    /// The label fields with their values, in the order given.
    pub fn label_pairs(&self) -> Vec<(String, String)> {
        self.labels.iter().filter_map(|k| self.fields.get(k).map(|v| (k.clone(), v.clone()))).collect()
    }
    pub fn link(mut self, l: &str) -> Self {
        self.link = Some(l.to_string()).filter(|l| !l.is_empty());
        self
    }
    pub fn action(mut self, a: Action) -> Self {
        self.action = a;
        self
    }
    pub fn dedup(mut self, k: &str) -> Self {
        self.dedup = Some(k.to_string()).filter(|k| !k.is_empty());
        self
    }
    /// `<source>.<kind>`
    pub fn name(&self) -> String {
        format!("{}.{}", self.source, self.kind)
    }
    /// The kind without its last segment (`problem` of `problem.opened`) —
    /// what a trigger and its resolution share; a one-segment kind is its
    /// own stem.
    pub fn stem(&self) -> &str {
        match self.kind.rsplit_once('.') {
            Some((s, _)) if !s.is_empty() => s,
            _ => &self.kind,
        }
    }
    /// What the event is about: the first of [`SUBJECT_FIELDS`] present
    /// (moni's problems: `<trigger>/<asset>`); empty when none is.
    pub fn subject(&self) -> String {
        if let (Some(t), Some(a)) = (self.fields.get("trigger"), self.fields.get("asset")) {
            return format!("{t}/{a}");
        }
        SUBJECT_FIELDS.iter().find_map(|f| self.fields.get(*f)).cloned().unwrap_or_default()
    }
    /// The dedup key: the caller's, else `<source>.<stem>:<subject>` — a
    /// trigger and its resolution share it (`wfen.run:r1`,
    /// `moni.problem:disk/h1`, `prot.legal-hold:case-7`).
    pub fn dedup_key(&self) -> String {
        // the family part under the family's name of today: an alert opened before a rename is found by its resolution
        renamed_families::current_prefix(&self.dedup.clone().unwrap_or_else(|| format!("{}.{}:{}", self.source, self.stem(), self.subject()))).into_owned()
    }
    /// The webhook payload.
    pub fn to_json(&self) -> Value {
        json!({
            "event": self.name(),
            "source": self.source,
            "kind": self.kind,
            "severity": self.severity.word(),
            "action": self.action.word(),
            "dedup_key": self.dedup_key(),
            "title": self.title,
            "text": self.text,
            "fields": self.fields,
            "link": self.link,
            "at": self.at,
            "host": self.host,
        })
    }
    /// The event back from [`Event::to_json`] (a kept notice), with its
    /// label fields.
    pub fn from_json(v: &Value, labels: &[String]) -> Result<Self, String> {
        let s = |k: &str| v[k].as_str().unwrap_or_default().to_string();
        let (source, kind) = (s("source"), s("kind"));
        if source.is_empty() || kind.is_empty() {
            return Err("an event needs its source and kind".into());
        }
        let fields: BTreeMap<String, String> = v["fields"].as_object().map(|m| m.iter().filter_map(|(k, x)| x.as_str().map(|x| (k.clone(), x.to_string()))).collect()).unwrap_or_default();
        Ok(Event {
            source,
            kind,
            severity: Severity::parse(&s("severity")).unwrap_or_default(),
            title: s("title"),
            text: s("text"),
            fields,
            link: v["link"].as_str().map(str::to_string),
            at: s("at"),
            host: s("host"),
            action: Action::parse(&s("action")).unwrap_or_default(),
            dedup: Some(s("dedup_key")).filter(|k| !k.is_empty()),
            labels: labels.to_vec(),
            id: None,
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
    /// `[SEVERITY] title`, `[RESOLVED] title` for a resolution
    pub fn head(&self) -> String {
        match self.action {
            Action::Resolve => format!("[RESOLVED] {}", self.title),
            Action::Trigger => format!("[{}] {}", self.severity.word().to_ascii_uppercase(), self.title),
        }
    }
}

// ── the configuration ──────────────────────────────────────────────────

/// The central configuration (`$AO_HOME/config/ntfr/notify.toml`): the
/// channels, the calendars and the default routes (layer `ao`, every
/// family's defaults).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default, deserialize_with = "channels::read_all")]
    pub channel: BTreeMap<String, Channel>,
    #[serde(default)]
    pub calendar: BTreeMap<String, Calendar>,
    #[serde(default)]
    pub route: Vec<Route>,
    /// the people the rotas name, with their channels ([`rota`])
    #[serde(default)]
    pub person: BTreeMap<String, rota::Person>,
    /// the on-call rotas
    #[serde(default)]
    pub rota: BTreeMap<String, rota::Rota>,
    /// the escalation policies a route names
    #[serde(default)]
    pub escalation: BTreeMap<String, rota::Escalation>,
    /// the message templates ([`template`])
    #[serde(default)]
    pub template: BTreeMap<String, template::Template>,
    /// the intakes of third-party alerts ([`intake`])
    #[serde(default)]
    pub intake: BTreeMap<String, intake::Intake>,
    /// the signed acknowledge links ([`acklink`])
    #[serde(default)]
    pub acklink: Option<acklink::AckLink>,
    /// the inhibition rules ([`silence`])
    #[serde(default)]
    pub inhibit: Vec<silence::Inhibit>,
    /// the silences kept by command ([`silence`]), read with the file
    #[serde(skip)]
    pub silences: Vec<silence::Silence>,
    /// moni's maintenance windows ([`silence`]), read with the file
    #[serde(skip)]
    pub maintenance: Vec<silence::Window>,
    /// the file it was read from
    #[serde(skip)]
    pub path: Option<PathBuf>,
    /// where an account's mail address comes from (a route's `to`); the
    /// command sets the account plane, the library knows none
    #[serde(skip)]
    pub address_of: Option<AddressOf>,
}

/// An account's mail address: `Ok(None)` = the account plane knows none,
/// `Err` = it could not be asked now (the message is sent later).
pub type AddressOf = fn(&str) -> Result<Option<String>, String>;

/// THE ESTATE'S ROOTS now — `fndn_prim::place`: AO_HOME (default
/// `/appl/ao`), AO_DATA (the variable, else its line in
/// `$AO_HOME/config/ao.env`, else `/dat/ao`; under a test never the live
/// estate), the environment read at each call.
pub fn roots() -> fndn_prim::Roots {
    fndn_prim::Roots::resolve(&|k| std::env::var(k).ok(), &|p| std::fs::read_to_string(p).ok(), std::env::current_exe().ok().as_deref())
}

/// The family that owns the notifier (its config and state directories).
pub const FAMILY: &str = "ntfr";

/// The layer of the central file's routes: the estate's defaults, named
/// `ao` as before the split (a route file of family ao or ntfr is never
/// read as a family layer — the central file is theirs).
pub const DEFAULTS: &str = "ao";

/// Is this the defaults layer (`ao`, or the notifier's own family)?
pub fn is_defaults(family: &str) -> bool {
    family == DEFAULTS || family == FAMILY
}

/// The central file's place: `$AO_HOME/config/ntfr/notify.toml`.
pub fn default_config_path() -> PathBuf {
    roots().home().join("config").join(FAMILY).join("notify.toml")
}

/// The central file: `AO_NOTIFY_CONFIG`, else
/// `$AO_HOME/config/ntfr/notify.toml`.
pub fn config_path() -> PathBuf {
    match std::env::var("AO_NOTIFY_CONFIG").ok().filter(|p| !p.is_empty()) {
        Some(p) => PathBuf::from(expand(&p)),
        None => default_config_path(),
    }
}

/// A family's route file: `$AO_NOTIFY_ROUTES_DIR/<family>/notify.toml` when
/// that is set (tests), else next to the central file's `config/` dir —
/// `<config>/<family>/notify.toml`, i.e. `$AO_HOME/config/<family>/notify.toml`.
pub fn family_routes_path(central: &Path, family: &str) -> PathBuf {
    if let Some(d) = std::env::var("AO_NOTIFY_ROUTES_DIR").ok().filter(|p| !p.is_empty()) {
        return PathBuf::from(expand(&d)).join(family).join("notify.toml");
    }
    // the central file lives in <config>/ntfr/: the family's is
    // <config>/<family>/
    match central.parent().and_then(Path::parent) {
        Some(cfg) if central.parent().and_then(|p| p.file_name()).and_then(|n| n.to_str()).is_some_and(is_defaults) => cfg.join(family).join("notify.toml"),
        _ => roots().home().join("config").join(family).join("notify.toml"),
    }
}

impl Config {
    /// Parse and check (a plain secret, a route to no channel: refused).
    pub fn parse(text: &str) -> Result<Self, String> {
        let c = Self::parse_unchecked(text)?;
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
        standins::apply(&mut c);
        contact::apply(&mut c);
        // what holds a notification back: the silences, moni's maintenance windows
        match silence::load(&silence::path()) {
            Ok(s) => c.silences = s,
            Err(e) => eprintln!("the silences are not in force: {e}"),
        }
        c.maintenance = silence::maintenance_file().map(|p| silence::load_windows(&p)).unwrap_or_default();
        Ok(Some(c))
    }

    /// The estate's configuration ([`config_path`]).
    pub fn load() -> Result<Option<Self>, String> {
        Self::read(&config_path())
    }

    /// What is wrong with it.
    pub fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        for (name, c) in &self.channel {
            out.extend(c.problems().into_iter().map(|p| format!("channel {name}: {p}")));
        }
        for (name, c) in &self.calendar {
            out.extend(c.problems().into_iter().map(|p| format!("calendar {name}: {p}")));
        }
        for (name, p) in &self.person {
            out.extend(p.channels.iter().filter(|c| !self.channel.contains_key(*c)).map(|c| format!("person {name}: no channel `{c}`")));
            for (i, r) in p.rules.iter().enumerate() {
                out.extend(r.problems(self).into_iter().map(|x| format!("person {name}: rule #{}: {x}", i + 1)));
            }
            if let Some(q) = &p.quiet {
                out.extend(q.problems().into_iter().map(|x| format!("person {name}: quiet: {x}")));
            }
        }
        for (name, r) in &self.rota {
            out.extend(r.problems(&self.person).into_iter().map(|p| format!("rota {name}: {p}")));
        }
        for (name, e) in &self.escalation {
            out.extend(e.problems(self).into_iter().map(|p| format!("escalation {name}: {p}")));
        }
        for (name, t) in &self.template {
            out.extend(t.problems().into_iter().map(|p| format!("template {name}: {p}")));
        }
        for (name, i) in &self.intake {
            out.extend(i.problems().into_iter().map(|p| format!("intake {name}: {p}")));
        }
        if let Some(a) = &self.acklink {
            out.extend(a.problems().into_iter().map(|p| format!("acklink: {p}")));
        }
        for (i, r) in self.inhibit.iter().enumerate() {
            out.extend(r.problems().into_iter().map(|p| format!("inhibit #{}: {p}", i + 1)));
        }
        out.extend(routes::route_problems(&self.route, DEFAULTS, self, true));
        out
    }

    /// Advice that refuses nothing (a retired Teams connector URL).
    pub fn notes(&self) -> Vec<String> {
        self.channel.iter().flat_map(|(n, c)| c.notes().into_iter().map(move |p| format!("channel {n}: {p}"))).collect()
    }

    /// The channels family ao's routes send `ev` to (each once, in route
    /// order) — no families' layers, no window, no throttle.
    pub fn route_of(&self, ev: &Event) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for r in self.route.iter().filter(|r| !r.off && r.matches(ev)) {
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
        let mut st = State::default();
        self.deliver_with(ev, channels, &mut st)
    }

    /// [`Config::deliver`] with the state a stateful destination keeps (an
    /// open icsf incident's id, the severity an alert opened with).
    pub fn deliver_with(&self, ev: &Event, channels: &[String], st: &mut State) -> Vec<Delivery> {
        self.deliver_templated(ev, channels, st, None)
    }

    /// [`Config::deliver_with`], each channel's message worded by its
    /// template ([`template`]): `route_template`, else its kind's.
    pub fn deliver_templated(&self, ev: &Event, channels: &[String], st: &mut State, route_template: Option<&str>) -> Vec<Delivery> {
        let by: BTreeMap<String, String> = route_template.map(|t| channels.iter().map(|c| (c.clone(), t.to_string())).collect()).unwrap_or_default();
        self.deliver_by(ev, channels, st, &by)
    }

    /// [`Config::deliver_with`] with a template per channel (`by`: channel →
    /// the template its route names; the others take their kind's).
    pub fn deliver_by(&self, ev: &Event, channels: &[String], st: &mut State, by: &BTreeMap<String, String>) -> Vec<Delivery> {
        channels
            .iter()
            .map(|name| match self.channel.get(name) {
                Some(c) => {
                    let (ev, why) = template::apply(self, ev, name, by.get(name).map(String::as_str));
                    let r = held::deliver(c, name, &ev, st, |st| send_with(c, name, &ev, st));
                    let mut d = Delivery::of(name, c.kind(), r);
                    if let Some(w) = why {
                        d.detail = format!("{}; {w}", d.detail);
                    }
                    d
                }
                None => Delivery { channel: name.clone(), kind: "?".into(), ok: false, detail: format!("no channel `{name}`") },
            })
            .collect()
    }

    /// Deliver `ev` where the effective routes of its family say
    /// ([`routes::Dispatch`]), with the estate's state file.
    pub fn notify(&self, ev: &Event) -> Vec<Delivery> {
        match Effective::load(self, &ev.source, ev.fields.get("family").map(String::as_str)) {
            Ok(eff) => eff.dispatch(ev).deliveries,
            Err(e) => vec![Delivery { channel: "—".into(), kind: "routes".into(), ok: false, detail: e }],
        }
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

/// THE ONE CALL a family makes: the estate's configuration, the effective
/// routes of the event's family, every delivery. No configuration = nothing
/// delivered (`Ok(vec![])`); a broken one is the `Err`. Never panics, never
/// fails the caller's work.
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

/// A reference of the fleet's one grammar (`fndn_prim::secret`: env: ·
/// file: · vault: · credential: · safe://), well formed or not — a
/// malformed one is refused when it is resolved, never taken as a value?
pub fn is_reference(v: &str) -> bool {
    use fndn_prim::secret::{RefError, SecretRef};
    matches!(SecretRef::parse(v), Ok(_) | Err(RefError::Malformed { .. }))
}

/// `$AO_HOME`, `$AO_DATA` and `${…}` of the environment.
pub fn expand(s: &str) -> String {
    let value = |name: &str| -> String {
        match name {
            "AO_HOME" => roots().home().display().to_string(),
            "AO_DATA" => roots().data().display().to_string(),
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

/// A value that may be a reference: the reference resolved through the
/// fleet's one resolution path (`fndn_prim::secret`, as the family `ntfr`;
/// a `file:` path's `$AO_HOME`, `$AO_DATA` and `${…}` expanded first), a
/// plain value (a URL, a host) as it is. A `safe://` reference is resolved
/// by safe's resolver — never sent as the value.
pub fn resolve(v: &str) -> Result<String, String> {
    use fndn_prim::secret::{Plain, SecretRef};
    let spelled = if v.starts_with("file:") { expand(v) } else { v.to_string() };
    let r = SecretRef::parse_with(&spelled, Plain::Allowed).map_err(|e| e.to_string())?;
    if let SecretRef::Plain(_) = r {
        return Ok(v.to_string());
    }
    let s = r.resolve("ntfr", "a notification channel").map_err(|e| e.to_string())?;
    s.text().map(str::to_string).ok_or_else(|| format!("{}: the secret is no UTF-8 text", r.shown()))
}

// ── small helpers ──────────────────────────────────────────────────────

/// This node's name (the host name), as an event carries it.
pub fn node_name() -> String {
    hostname()
}

pub(crate) fn hostname() -> String {
    std::env::var("AO_NODE")
        .ok()
        .filter(|n| !n.is_empty())
        .or_else(|| std::fs::read_to_string("/proc/sys/kernel/hostname").ok())
        .map(|h| h.trim().to_string())
        .unwrap_or_else(|| "localhost".into())
}

/// Now, RFC 3339 UTC, whole seconds.
pub fn now_rfc3339() -> String {
    chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

#[cfg(any(test, feature = "testkit"))]
pub mod testkit;

#[cfg(test)]
mod tests {
    use super::*;

    /// The resolver this crate had before the fleet's.
    mod legacy {
        use super::super::expand;
        pub fn is_reference(v: &str) -> bool {
            v.starts_with("env:") || v.starts_with("file:")
        }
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
    }

    /// The old resolver and the fleet's differ only by the expected
    /// divergences (fndn-prim fixtures/expected-divergences.tsv): safe://
    /// is resolved (against a stub of safe's resolver) instead of being
    /// sent as the webhook's URL.
    #[test]
    fn the_resolution_differs_only_by_its_expected_divergences() {
        use fndn_prim::fixtures::{assert_divergences, RefWorld};
        let w = RefWorld::new();
        let mut cases = w.cases();
        cases.extend(["https://hooks.example/T0/B0/x", "http://127.0.0.1:9/hook", "smtp.example:587"].map(String::from));
        let file_rule = "a file read without the secret-file rule";
        let literal = "safe:// refused, or passed through as the literal value";
        assert_divergences(
            "secret-ref",
            "ntfr lib.rs resolve",
            &cases,
            |r| legacy::resolve(r).ok(),
            |r| resolve(r).ok(),
            &[
                (w.get("env-empty"), "env:NAME set but empty is a value"),
                (w.get("file-two-line-ends"), "every trailing"),
                (w.get("file-644"), file_rule),
                (w.get("file-symlink"), file_rule),
                (w.get("file-dotdot"), file_rule),
                (w.get("vault"), literal),
                (w.get("safe"), literal),
                (w.get("safe-malformed"), literal),
                (w.get("credential"), literal),
            ],
        );
        assert_eq!(resolve("safe://bao/kv/hook#url").unwrap(), "value-of-safe://bao/kv/hook#url");
        assert!(w.calls().contains("--family ntfr --reason a notification channel"), "{}", w.calls());
        for r in w.cases() {
            assert!(legacy::is_reference(&r) <= is_reference(&r) || r.starts_with("file:relative"), "{r}: a reference stays one");
        }
    }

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
kind = "slack"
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
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o600)).unwrap();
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
    fn dedup_keys_join_a_trigger_and_its_resolution() {
        assert_eq!(ev().dedup_key(), "wfen.run:r1");
        let open = Event::new("moni", "problem.opened", Severity::Warning, "x").field("trigger", "disk").field("asset", "h1");
        let done = Event::new("moni", "problem.resolved", Severity::Info, "x").field("trigger", "disk").field("asset", "h1");
        assert_eq!(open.dedup_key(), done.dedup_key());
        assert_eq!((open.action, done.action), (Action::Trigger, Action::Resolve));
        let placed = Event::new("prot", "legal-hold.placed", Severity::Warning, "x").field("case", "c7");
        let released = Event::new("prot", "legal-hold.released", Severity::Info, "x").field("case", "c7");
        assert_eq!(placed.dedup_key(), "prot.legal-hold:c7");
        assert_eq!(released.dedup_key(), "prot.legal-hold:c7");
        assert_eq!(released.action, Action::Resolve);
        assert_eq!(ev().dedup("mine").dedup_key(), "mine");
    }

    #[test]
    fn family_route_files_sit_next_to_the_central_one() {
        assert_eq!(family_routes_path(Path::new("/x/config/ntfr/notify.toml"), "wfen"), PathBuf::from("/x/config/wfen/notify.toml"));
        assert!(is_defaults("ao") && is_defaults("ntfr") && !is_defaults("wfen"));
    }
}

/// THE ROOTS MATRIX AND THE DIFFERENTIAL TEST of the migration onto
/// `fndn_prim::place` (env × ao.env × the test guard).
#[cfg(test)]
mod roots_tests {
    use std::path::{Path, PathBuf};

    /// The child of [`the_roots_matrix`]: prints what this crate resolves,
    /// in a process of its own.
    #[test]
    fn roots_matrix_child() {
        if std::env::var_os("NTFR_ROOTS_CHILD").is_none() {
            return;
        }
        println!("@roots:HOME={}", crate::expand("$AO_HOME"));
        println!("@roots:DATA={}", crate::expand("$AO_DATA"));
    }

    /// Each case a process of its own: AO_DATA given; the ao.env of an
    /// AO_HOME given; nothing given (under a test never the live /dat/ao);
    /// a blank variable is not given.
    #[test]
    fn the_roots_matrix() {
        let t = std::env::temp_dir().join(format!("NTFR_ROOTS_CHILD-{}", std::process::id()));
        std::fs::create_dir_all(t.join("h/config")).unwrap();
        std::fs::write(t.join("h/config/ao.env"), "# the estate\nexport AO_DATA=\"/from/aoenv\"\n").unwrap();
        let h = t.join("h");
        let run = |vars: &[(&str, &Path)]| -> (PathBuf, PathBuf) {
            let mut c = std::process::Command::new(std::env::current_exe().unwrap());
            c.args(["--exact", "roots_tests::roots_matrix_child", "--nocapture", "--test-threads=1"]).env_remove("AO_DATA").env_remove("AO_HOME").env("NTFR_ROOTS_CHILD", "1");
            for (k, v) in vars {
                c.env(k, v);
            }
            let o = c.output().unwrap();
            let text = String::from_utf8_lossy(&o.stdout).to_string();
            let get = |k: &str| text.lines().find_map(|l| l.find(&format!("@roots:{k}")).map(|i| l[i + k.len() + 7..].to_string())).map(PathBuf::from).unwrap_or_else(|| panic!("{k} in {text}"));
            (get("HOME="), get("DATA="))
        };
        let (_, d) = run(&[("AO_DATA", Path::new("/d"))]);
        assert_eq!(d, PathBuf::from("/d"));
        let (home, d) = run(&[("AO_HOME", &h)]);
        assert_eq!((home, d), (h.clone(), PathBuf::from("/from/aoenv")), "the ao.env of the AO_HOME given");
        let (home, d) = run(&[]);
        assert_eq!(home, PathBuf::from("/appl/ao"));
        assert!(!d.starts_with("/dat/ao") && d.to_string_lossy().contains("ao-data-unset-"), "never the live estate under a test: {}", d.display());
        let (home, d) = run(&[("AO_HOME", Path::new(" ")), ("AO_DATA", Path::new(" "))]);
        assert_eq!(home, PathBuf::from("/appl/ao"), "a blank AO_HOME is not given");
        assert!(d.to_string_lossy().contains("ao-data-unset-"), "a blank AO_DATA is not given: {}", d.display());
        let _ = std::fs::remove_dir_all(&t);
    }

    fn resolve(vars: &[(&str, &str)], ao_env: Option<&str>, exe: Option<&str>) -> fndn_prim::Roots {
        let env = |k: &str| vars.iter().find(|(n, _)| *n == k).map(|(_, v)| v.to_string());
        let read = |p: &Path| ao_env.filter(|_| p.ends_with("config/ao.env")).map(str::to_string);
        fndn_prim::Roots::resolve(&env, &read, exe.map(Path::new))
    }

    /// THE OLD RESOLVER, kept for the differential test: (AO_HOME, AO_DATA;
    /// `None`: none resolved).
    fn legacy(vars: &[(&str, &str)], ao_env: Option<&str>) -> (PathBuf, Option<PathBuf>) {
        let get = |k: &str| vars.iter().find(|(n, _)| *n == k).map(|(_, v)| v.to_string());
        let _ = ao_env;
        let home = PathBuf::from(get("AO_HOME").filter(|v| !v.is_empty()).unwrap_or_else(|| "/appl/ao".into()));
        (home, Some(PathBuf::from(get("AO_DATA").filter(|v| !v.is_empty()).unwrap_or_else(|| "/dat/ao".into()))))
    }

    /// OLD VERSUS NEW over the roots matrix: every difference is an
    /// expected divergence (fndn-prim fixtures expected-divergences.tsv,
    /// class roots) — the AO_DATA line of ao.env is read (the variables only before); under a test never the live /dat/ao (the scratch directory); a blank variable is not given.
    #[test]
    fn differential_old_and_new_roots() {
        let envs: &[&[(&str, &str)]] = &[&[], &[("AO_DATA", "/d")], &[("AO_DATA", "")], &[("AO_DATA", " ")], &[("AO_HOME", "/h")], &[("AO_HOME", "/h"), ("AO_DATA", "/d")], &[("AO_HOME", " ")], &[("AO_HOME", "/h"), ("CARGO_MANIFEST_DIR", "/w")], &[("CARGO_MANIFEST_DIR", "/w")]];
        let files = [None, Some("AO_DATA=/e"), Some("export AO_DATA=\"/q\"\nAO_DATA=/last"), Some("AO_DATA='/s' # the estate"), Some("AO_DATA=")];
        let exes = [Some("/appl/ao/bin/aoex-x"), Some("/w/op/x/target/debug/aoex-x"), None];
        let mut differed = 0;
        for vars in envs {
            let blank = |k: &str| vars.iter().any(|(n, v)| *n == k && v.trim().is_empty());
            for f in files {
                let (old_home, old_data) = legacy(vars, f);
                for exe in exes {
                    let new = resolve(vars, f, exe);
                    if old_home != new.home() {
                        differed += 1;
                        assert!(blank("AO_HOME"), "{vars:?} {f:?} {exe:?}: home {} → {}", old_home.display(), new.home().display());
                    }
                    if old_data.as_deref() != Some(new.data()) {
                        differed += 1;
                        let why = matches!(new.data_from(), fndn_prim::place::DataFrom::AoEnv(_) | fndn_prim::place::DataFrom::Scratch) || blank("AO_DATA") || (old_data.is_none() && new.data_from() == &fndn_prim::place::DataFrom::Default);
                        assert!(why, "{vars:?} {f:?} {exe:?}: data {old_data:?} → {} ({:?})", new.data().display(), new.data_from());
                    }
                    if new.under_test() {
                        assert_ne!(new.data(), Path::new("/dat/ao"), "{vars:?} {f:?} {exe:?}");
                    }
                }
            }
        }
        assert!(differed > 0);
    }
}
