//! SERVICENOW — the two-way ITOM link: an AO problem becomes a ServiceNow
//! Event Management event (`mode = "event"`, the default: POST
//! `/api/global/em/jsonv2`, the alert rules of the instance turn it into an
//! alert) or an incident (`mode = "incident"`: the Table API, POST
//! `/api/now/table/incident`); its resolution clears the event (severity 0)
//! or resolves the incident (state 6 with the close code). What ServiceNow
//! makes of it flows back with `aoex ntfr sync tickets` ([`sync`]): the
//! incident's or alert's NUMBER and STATE are kept with the open problem, and
//! once someone works on it there (an incident In Progress or On Hold, an
//! alert acknowledged, either resolved) the AO problem is acknowledged by
//! `servicenow` with the number and the state as its comment
//! (`aoex moni acknowledge problem`).
//!
//! THE CONNECTION: `instance` (`acme.service-now.com`, an `https://` prefix
//! is added) and the credentials — `username` with `password` (a REFERENCE)
//! or `token` (a REFERENCE, an OAuth bearer token) — or `connection`, the
//! name of a prvd connection of type `servicenow`
//! (`$AO_HOME/config/ntfr/connections/servicenow/<name>.yaml`, else
//! `$AO_HOME/config/connections/servicenow/<name>.yaml`: `instance_url`,
//! `auth_method` basic | oauth, `user`, `client_id`, and the secrets
//! `password` / `client_secret` as `<secret>_env` or `<secret>_file`). A
//! secret is never logged, never shown, never part of a dry run.
//!
//! THE MAPPING, every key with a working default:
//!
//! - severity → Event Management severity (`severity`): critical 1
//!   (Critical) · error 2 (Major) · warning 4 (Warning) · info 5 (OK);
//!   a resolution is 0 (Clear);
//! - severity → incident impact / urgency (`impact_urgency`): critical 1/1 ·
//!   error 1/2 · warning 2/2 · info 3/3 (ServiceNow's priority matrix makes
//!   the priority of them);
//! - the assignment group: `assignment_groups` by the event's family
//!   (`moni = "Monitoring"`), else `assignment_group`, else none — the
//!   instance's own assignment rules decide;
//! - `source` (em_event.source, default `AO`), `event_class` (default
//!   `AO <family>`), `caller` and `category` of an incident (default none),
//!   `close_code` (default `Solved (Permanently)`).
//!
//! ONE TICKET PER PROBLEM: the dedup key is the event's `message_key` and
//! the incident's `correlation_id`; a repeat is a work note on the open
//! incident, a lost state finds the open incident by its correlation id
//! before it opens a second one. A correlated group (moni's
//! `moni.group:<id>` key) is ONE ticket, cleared or resolved when its last
//! member resolves. An event ServiceNow itself raised (`servicenow.*`) or an
//! acknowledgement that came from ServiceNow (`by = servicenow`) is never
//! sent back: no loop.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::Deserialize;
use serde_json::{json, Value};

use crate::channels::{opt, timeout};
use crate::http::{b64, pct, Req};
use crate::state::Open;
use crate::{is_reference, Action, Event, Severity, State};

/// `event | incident`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SnMode {
    /// Event Management: an event per problem, the alert rules decide
    #[default]
    Event,
    /// an incident per problem (the Table API)
    Incident,
}

impl SnMode {
    pub fn word(self) -> &'static str {
        match self {
            SnMode::Event => "event",
            SnMode::Incident => "incident",
        }
    }
}

/// `kind = "servicenow"`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Servicenow {
    /// `acme.service-now.com` or a full base URL; empty = the connection's
    #[serde(default)]
    pub instance: Option<String>,
    /// a prvd connection of type `servicenow` (instance and credentials)
    #[serde(default)]
    pub connection: Option<String>,
    #[serde(default)]
    pub mode: SnMode,
    #[serde(default)]
    pub username: Option<String>,
    /// a REFERENCE
    #[serde(default)]
    pub password: Option<String>,
    /// a REFERENCE: an OAuth bearer token
    #[serde(default)]
    pub token: Option<String>,
    /// em_event.source (default `AO`)
    #[serde(default)]
    pub source: Option<String>,
    /// em_event.event_class (default `AO <family>`)
    #[serde(default)]
    pub event_class: Option<String>,
    /// the group every ticket goes to; none = the instance's assignment rules
    #[serde(default)]
    pub assignment_group: Option<String>,
    /// the group by the event's family (`moni = "Monitoring"`), before `assignment_group`
    #[serde(default)]
    pub assignment_groups: BTreeMap<String, String>,
    /// AO severity → Event Management severity (1 Critical … 5 OK)
    #[serde(default)]
    pub severity: BTreeMap<String, u8>,
    /// AO severity → incident [impact, urgency] (1 high … 3 low)
    #[serde(default)]
    pub impact_urgency: BTreeMap<String, [u8; 2]>,
    /// an incident's caller (a user name or sys_id); none = the integration user
    #[serde(default)]
    pub caller: Option<String>,
    /// an incident's category; none = the event's `category` field, else none
    #[serde(default)]
    pub category: Option<String>,
    /// an incident's close code on resolution (default `Solved (Permanently)`)
    #[serde(default)]
    pub close_code: Option<String>,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
    #[serde(default)]
    pub retries: Option<u32>,
}

pub const DEFAULT_SOURCE: &str = "AO";
pub const DEFAULT_CLOSE_CODE: &str = "Solved (Permanently)";
/// The account an acknowledgement made from ServiceNow is recorded under.
pub const ACCOUNT: &str = "servicenow";

const SEVERITIES: &[&str] = &["info", "warning", "error", "critical"];

impl Servicenow {
    /// The Event Management severity of an AO severity.
    pub fn em_severity(&self, s: Severity) -> u8 {
        self.severity.get(s.word()).copied().unwrap_or(match s {
            Severity::Critical => 1,
            Severity::Error => 2,
            Severity::Warning => 4,
            Severity::Info => 5,
        })
    }

    /// An incident's impact and urgency of an AO severity.
    pub fn impact_urgency_of(&self, s: Severity) -> (u8, u8) {
        self.impact_urgency.get(s.word()).map(|[i, u]| (*i, *u)).unwrap_or(match s {
            Severity::Critical => (1, 1),
            Severity::Error => (1, 2),
            Severity::Warning => (2, 2),
            Severity::Info => (3, 3),
        })
    }

    /// The assignment group of an event: by its family, else the channel's.
    pub fn group_of(&self, ev: &Event) -> Option<String> {
        let fam = ev.fields.get("family").unwrap_or(&ev.source);
        self.assignment_groups.get(fam).or_else(|| self.assignment_groups.get(&ev.source)).or(self.assignment_group.as_ref()).cloned()
    }

    pub fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        for (k, v) in [("password", &self.password), ("token", &self.token)] {
            if let Some(v) = v {
                if !is_reference(v) {
                    out.push(format!("{k} is a secret — give it by reference (env:NAME, file:PATH, vault:…, credential:<name> or safe://…), never in plain configuration"));
                }
            }
        }
        if self.instance.as_deref().unwrap_or("").trim().is_empty() && self.connection.is_none() {
            out.push("`instance` (acme.service-now.com) or `connection` (a prvd connection of type servicenow) is missing".into());
        }
        if self.connection.is_none() && self.token.is_none() && self.password.is_none() {
            out.push("no credentials: `username` with `password`, `token`, or a `connection`".into());
        }
        if self.password.is_some() && self.username.is_none() {
            out.push("a password without a username".into());
        }
        for (k, v) in &self.severity {
            if !SEVERITIES.contains(&k.as_str()) {
                out.push(format!("severity.{k}: info | warning | error | critical"));
            } else if !(1..=5).contains(v) {
                out.push(format!("severity.{k} = {v}: an Event Management severity 1 (Critical) … 5 (OK)"));
            }
        }
        for (k, [i, u]) in &self.impact_urgency {
            if !SEVERITIES.contains(&k.as_str()) {
                out.push(format!("impact_urgency.{k}: info | warning | error | critical"));
            } else if !(1..=3).contains(i) || !(1..=3).contains(u) {
                out.push(format!("impact_urgency.{k} = [{i}, {u}]: impact and urgency 1 (high) … 3 (low)"));
            }
        }
        if let Some(c) = &self.connection {
            if c.trim().is_empty() || c.contains('/') || c.contains("..") {
                out.push(format!("connection `{c}`: a connection name, not a path"));
            }
        }
        out
    }

    pub fn target(&self) -> String {
        let at = match (&self.instance, &self.connection) {
            (Some(i), _) if !i.trim().is_empty() => crate::channels::shown_url(&base_url(i)),
            (_, Some(c)) => format!("connection {c}"),
            _ => "?".into(),
        };
        match self.mode {
            SnMode::Event => format!("event management {at}"),
            SnMode::Incident => format!("incidents {at}"),
        }
    }
}

/// `acme.service-now.com` → `https://acme.service-now.com`; a URL stays.
pub fn base_url(instance: &str) -> String {
    let i = instance.trim().trim_end_matches('/');
    if i.starts_with("http://") || i.starts_with("https://") {
        i.to_string()
    } else {
        format!("https://{i}")
    }
}

// ── the connection ─────────────────────────────────────────────────────

/// The instance and the Authorization header, resolved — never printed.
pub(crate) struct Conn {
    pub base: String,
    auth: String,
}

impl std::fmt::Debug for Conn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Conn").field("base", &self.base).field("auth", &"<redacted>").finish()
    }
}

/// Where a prvd connection of type servicenow is read: the family's own
/// directory first, then the shared one.
pub fn connection_paths(name: &str) -> Vec<PathBuf> {
    connection_paths_in(crate::roots().home(), name)
}

fn connection_paths_in(home: &std::path::Path, name: &str) -> Vec<PathBuf> {
    vec![
        home.join("config").join(crate::FAMILY).join("connections").join("servicenow").join(format!("{name}.yaml")),
        home.join("config").join("connections").join("servicenow").join(format!("{name}.yaml")),
    ]
}

/// A connection file's top-level `key: value` lines (the connection
/// instances are flat; a comment or an indented line is skipped).
fn flat_yaml(text: &str) -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    for l in text.lines() {
        if l.starts_with([' ', '\t', '#', '-']) {
            continue;
        }
        if let Some((k, v)) = l.split_once(':') {
            let v = v.split(" #").next().unwrap_or("").trim().trim_matches('"').trim_matches('\'');
            if !k.trim().is_empty() && !v.is_empty() {
                m.insert(k.trim().to_string(), v.to_string());
            }
        }
    }
    m
}

/// A secret of a connection, prvd's field form of the fleet's grammar
/// (`fndn_prim::secret::SecretRef::from_fields`): `<name>_ref` (safe://,
/// vault:, credential:, env:, file:), `<name>_file` or `<name>_env`, in that
/// precedence; a plain `<name>` is refused (secrets only by reference).
fn conn_secret(m: &BTreeMap<String, String>, name: &str) -> Result<Option<String>, String> {
    if m.contains_key(name) {
        return Err(format!("connection field `{name}` is a secret in plain text — use {name}_ref, {name}_env or {name}_file"));
    }
    let get = |k: &str| m.get(k).cloned();
    match fndn_prim::SecretRef::from_fields(&get, name).map_err(|e| format!("connection field `{name}`: {e}"))? {
        Some(r) => {
            let s = r.resolve("ntfr", "a ServiceNow connection").map_err(|e| format!("connection field `{name}`: {e}"))?;
            s.text().map(|v| Some(v.to_string())).ok_or_else(|| format!("connection field `{name}`: the secret is no UTF-8 text"))
        }
        None => Ok(None),
    }
}

pub(crate) fn connect(s: &Servicenow) -> Result<Conn, String> {
    connect_in(s, crate::roots().home())
}

fn connect_in(s: &Servicenow, home: &std::path::Path) -> Result<Conn, String> {
    let mut instance = s.instance.clone().filter(|i| !i.trim().is_empty());
    let mut user = s.username.clone();
    let mut password = opt(&s.password)?;
    let token = opt(&s.token)?;
    let mut oauth: Option<(String, String)> = None;
    if let Some(name) = &s.connection {
        let path = connection_paths_in(home, name).into_iter().find(|p| p.is_file()).ok_or_else(|| format!("servicenow connection `{name}`: no file {}", connection_paths_in(home, name).iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(" or ")))?;
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let m = flat_yaml(&text);
        if instance.is_none() {
            instance = m.get("instance_url").cloned();
        }
        if user.is_none() {
            user = m.get("user").cloned();
        }
        if password.is_none() {
            password = conn_secret(&m, "password")?;
        }
        if m.get("auth_method").map(String::as_str) == Some("oauth") && token.is_none() {
            let id = m.get("client_id").cloned().ok_or_else(|| format!("{}: auth_method oauth needs client_id", path.display()))?;
            let secret = conn_secret(&m, "client_secret")?.ok_or_else(|| format!("{}: auth_method oauth needs client_secret_env or client_secret_file", path.display()))?;
            oauth = Some((id, secret));
        }
    }
    let base = base_url(&instance.ok_or("servicenow: no instance (`instance` or the connection's instance_url)")?);
    let auth = if let Some(t) = token {
        format!("Bearer {t}")
    } else if let Some((id, secret)) = oauth {
        let url = format!("{base}/oauth_token.do");
        let a = Req::form(&url, &[("grant_type", "client_credentials"), ("client_id", &id), ("client_secret", &secret)]).limits(timeout(s.timeout_secs), Some(0)).send().map_err(|e| format!("servicenow oauth: {e}"))?;
        let v: Value = serde_json::from_str(&a.body).map_err(|e| format!("servicenow oauth: {e}"))?;
        format!("Bearer {}", v["access_token"].as_str().ok_or("servicenow oauth: no access_token in the answer")?)
    } else {
        let (u, p) = (user.ok_or("servicenow: no username")?, password.ok_or("servicenow: no password")?);
        format!("Basic {}", b64(format!("{u}:{p}").as_bytes()))
    };
    Ok(Conn { base, auth })
}

impl Conn {
    fn call(&self, s: &Servicenow, method: &str, path: &str, body: Option<&Value>) -> Result<Value, String> {
        let url = format!("{}{path}", self.base);
        let empty = Value::Null;
        let mut r = Req::json(method, &url, body.unwrap_or(&empty)).limits(timeout(s.timeout_secs), Some(s.retries.unwrap_or(crate::http::RETRIES)));
        if body.is_none() {
            r.body.clear();
        }
        let a = r.header("Accept", "application/json").header("Authorization", &self.auth).send().map_err(|e| format!("servicenow {method} {path}: {e}"))?;
        if a.body.trim().is_empty() {
            return Ok(Value::Null);
        }
        serde_json::from_str(&a.body).map_err(|e| format!("servicenow {method} {path}: not JSON ({e})"))
    }
}

// ── the payloads (pure: the dry run shows them) ────────────────────────

fn family_of(ev: &Event) -> String {
    ev.fields.get("family").cloned().unwrap_or_else(|| ev.source.clone())
}

fn one_line(s: &str) -> String {
    s.replace(['\r', '\n'], " ")
}

/// The Event Management record of an event: `clear` sends severity 0.
pub fn em_record(s: &Servicenow, ev: &Event, clear: bool) -> Value {
    let resource = ev.fields.get("asset").cloned().unwrap_or_default();
    let node = resource.split(['#', '/']).next_back().unwrap_or("").to_string();
    let mut info = serde_json::Map::new();
    for (k, v) in &ev.fields {
        info.insert(k.clone(), json!(v));
    }
    info.insert("ao_event".into(), json!(ev.name()));
    info.insert("ao_host".into(), json!(ev.host));
    if let Some(l) = &ev.link {
        info.insert("ao_link".into(), json!(l));
    }
    if let Some(g) = s.group_of(ev) {
        info.insert("assignment_group".into(), json!(g));
    }
    let desc = if ev.text.is_empty() { ev.title.clone() } else { format!("{}\n{}", ev.title, ev.text) };
    json!({
        "source": s.source.clone().unwrap_or_else(|| DEFAULT_SOURCE.into()),
        "event_class": s.event_class.clone().unwrap_or_else(|| format!("AO {}", family_of(ev))),
        "node": node,
        "resource": resource,
        "metric_name": ev.fields.get("trigger").cloned().unwrap_or_else(|| ev.kind.clone()),
        "type": ev.name(),
        "severity": if clear { "0".to_string() } else { s.em_severity(ev.severity).to_string() },
        "message_key": ev.dedup_key(),
        "description": desc,
        "time_of_event": ev.at.replace('T', " ").trim_end_matches('Z').split('.').next().unwrap_or("").to_string(),
        "additional_info": Value::Object(info).to_string(),
    })
}

/// The incident a trigger opens.
pub fn incident_body(s: &Servicenow, ev: &Event) -> Value {
    let (i, u) = s.impact_urgency_of(ev.severity);
    let mut b = json!({
        "short_description": one_line(&format!("[AO {}] {}", ev.name(), ev.title)).chars().take(160).collect::<String>(),
        "description": format!("{}\n\n{}\nevent: {}\nkey: {}\nhost: {}{}", ev.title, ev.text, ev.name(), ev.dedup_key(), ev.host, ev.link.as_ref().map(|l| format!("\nlink: {l}")).unwrap_or_default()),
        "impact": i.to_string(),
        "urgency": u.to_string(),
        "correlation_id": ev.dedup_key(),
        "correlation_display": "AO",
        "contact_type": "monitoring",
    });
    if let Some(g) = s.group_of(ev) {
        b["assignment_group"] = json!(g);
    }
    if let Some(c) = &s.caller {
        b["caller_id"] = json!(c);
    }
    if let Some(c) = s.category.clone().or_else(|| ev.fields.get("category").cloned()) {
        b["category"] = json!(c);
    }
    if let Some(ci) = ev.fields.get("ci") {
        b["cmdb_ci"] = json!(ci);
    }
    b
}

/// The resolution of an incident.
pub fn resolve_body(s: &Servicenow, ev: &Event) -> Value {
    json!({
        "state": "6",
        "close_code": s.close_code.clone().unwrap_or_else(|| DEFAULT_CLOSE_CODE.into()),
        "close_notes": one_line(&format!("{} — resolved by {} ({})", ev.title, ev.name(), ev.dedup_key())),
    })
}

pub const EVENT_API: &str = "/api/global/em/jsonv2";
pub const INCIDENT_API: &str = "/api/now/table/incident";
pub const ALERT_API: &str = "/api/now/table/em_alert";

/// What a delivery of `ev` would send — method, path, body — for the dry
/// run (no state read: a trigger is shown as the first one).
pub fn preview(s: &Servicenow, ev: &Event) -> Value {
    let base = match (&s.instance, &s.connection) {
        (Some(i), _) if !i.trim().is_empty() => base_url(i),
        (_, Some(c)) => format!("<connection {c}>"),
        _ => "?".into(),
    };
    let acked = ev.kind.ends_with(".acknowledged");
    let (method, path, body) = match (s.mode, ev.action, acked) {
        (SnMode::Event, _, true) => ("PATCH", format!("{ALERT_API}/<the alert's sys_id>"), json!({ "acknowledged": "true", "work_notes": ack_note(ev) })),
        (SnMode::Event, Action::Trigger, _) => ("POST", EVENT_API.to_string(), json!({ "records": [em_record(s, ev, false)] })),
        (SnMode::Event, Action::Resolve, _) => ("POST", EVENT_API.to_string(), json!({ "records": [em_record(s, ev, true)] })),
        (SnMode::Incident, _, true) => ("PATCH", format!("{INCIDENT_API}/<the open incident's sys_id>"), json!({ "work_notes": ack_note(ev) })),
        (SnMode::Incident, Action::Trigger, _) => ("POST", INCIDENT_API.to_string(), incident_body(s, ev)),
        (SnMode::Incident, Action::Resolve, _) => ("PATCH", format!("{INCIDENT_API}/<the open incident's sys_id>"), resolve_body(s, ev)),
    };
    json!({ "mode": s.mode.word(), "method": method, "url": format!("{base}{path}"), "body": body })
}

fn ack_note(ev: &Event) -> String {
    let by = ev.fields.get("by").cloned().unwrap_or_else(|| "?".into());
    let mut n = format!("Acknowledged in AO by {by}: {}", ev.title);
    if let Some(c) = ev.fields.get("comment") {
        n.push_str(&format!(" — {c}"));
    }
    one_line(&n)
}

fn member(ev: &Event) -> String {
    let m = ev.subject();
    if m.is_empty() {
        ev.dedup_key()
    } else {
        m
    }
}

// ── the delivery ───────────────────────────────────────────────────────

pub(crate) fn send(s: &Servicenow, name: &str, ev: &Event, st: &mut State) -> Result<String, String> {
    if ev.source == ACCOUNT {
        return Ok("not sent: a servicenow event never goes back to ServiceNow".into());
    }
    let acked = ev.kind.ends_with(".acknowledged");
    if acked && ev.fields.get("by").map(String::as_str) == Some(ACCOUNT) {
        return Ok("not sent: the acknowledgement came from ServiceNow".into());
    }
    let key = ev.dedup_key();
    let who = member(ev);
    let open = st.open_of(name, &key).cloned();
    if acked {
        let Some(o) = open else { return Ok(format!("no open ServiceNow ticket for {key}")) };
        let c = connect(s)?;
        return match (s.mode, &o.id, &o.remote_id) {
            (SnMode::Incident, Some(id), _) => {
                c.call(s, "PATCH", &format!("{INCIDENT_API}/{}", pct(id)), Some(&json!({ "work_notes": ack_note(ev) })))?;
                Ok(format!("noted the acknowledgement on {}", o.number.as_deref().unwrap_or(id)))
            }
            (SnMode::Event, _, Some(alert)) => {
                c.call(s, "PATCH", &format!("{ALERT_API}/{}", pct(alert)), Some(&json!({ "acknowledged": "true", "work_notes": ack_note(ev) })))?;
                Ok(format!("acknowledged {}", o.number.as_deref().unwrap_or(alert)))
            }
            _ => Ok(format!("no ServiceNow alert known yet for {key} (`sync tickets` reads it)")),
        };
    }
    let c = connect(s)?;
    match (s.mode, ev.action) {
        (SnMode::Event, Action::Trigger) => {
            c.call(s, "POST", EVENT_API, Some(&json!({ "records": [em_record(s, ev, false)] })))?;
            let mut o = open.unwrap_or(Open { severity: ev.severity, at: chrono::Utc::now().timestamp(), ..Default::default() });
            if !o.members.contains(&who) {
                o.members.push(who);
            }
            let n = o.members.len();
            st.set_open(name, &key, o);
            Ok(format!("event sent (message_key {key}, {n} member(s))"))
        }
        (SnMode::Event, Action::Resolve) => {
            let Some(mut o) = open else { return Ok(format!("no open ServiceNow event for {key}")) };
            o.members.retain(|m| m != &who);
            if !o.members.is_empty() {
                let left = o.members.len();
                st.set_open(name, &key, o);
                return Ok(format!("{key}: {who} resolved, {left} member(s) still open"));
            }
            c.call(s, "POST", EVENT_API, Some(&json!({ "records": [em_record(s, ev, true)] })))?;
            st.close(name, &key);
            Ok(format!("cleared {key}"))
        }
        (SnMode::Incident, Action::Trigger) => {
            if let Some(mut o) = open.filter(|o| o.id.is_some()) {
                let id = o.id.clone().unwrap_or_default();
                let new = !o.members.contains(&who);
                let note = if new { format!("{who} joins this incident ({}): {}", ev.name(), ev.title) } else { format!("again: {} ({})", ev.title, ev.name()) };
                c.call(s, "PATCH", &format!("{INCIDENT_API}/{}", pct(&id)), Some(&json!({ "work_notes": one_line(&note) })))?;
                if new {
                    o.members.push(who);
                }
                let n = o.members.len();
                let num = o.number.clone().unwrap_or(id);
                st.set_open(name, &key, o);
                return Ok(format!("updated {num} for {key} ({n} member(s))"));
            }
            // a lost state: the open incident of this correlation id, before a second one
            let q = format!("{INCIDENT_API}?sysparm_query={}&sysparm_fields=sys_id,number,state&sysparm_limit=1", pct(&format!("correlation_id={key}^active=true")));
            let found = c.call(s, "GET", &q, None)?;
            let (rec, verb) = match found["result"].as_array().and_then(|a| a.first()).cloned() {
                Some(r) => {
                    c.call(s, "PATCH", &format!("{INCIDENT_API}/{}", pct(r["sys_id"].as_str().unwrap_or_default())), Some(&json!({ "work_notes": one_line(&format!("again: {} ({})", ev.title, ev.name())) })))?;
                    (r, "found open")
                }
                None => (c.call(s, "POST", INCIDENT_API, Some(&incident_body(s, ev)))?["result"].clone(), "opened"),
            };
            let id = rec["sys_id"].as_str().ok_or("servicenow: no sys_id in the answer")?.to_string();
            let number = rec["number"].as_str().map(str::to_string);
            let label = number.clone().unwrap_or_else(|| id.clone());
            st.set_open(name, &key, Open { severity: ev.severity, id: Some(id), at: chrono::Utc::now().timestamp(), members: vec![who], number, remote_state: rec["state"].as_str().map(state_word_incident), ..Default::default() });
            Ok(format!("{verb} {label}"))
        }
        (SnMode::Incident, Action::Resolve) => match open {
            Some(mut o) if o.id.is_some() => {
                let id = o.id.clone().unwrap_or_default();
                let label = o.number.clone().unwrap_or_else(|| id.clone());
                o.members.retain(|m| m != &who);
                if !o.members.is_empty() {
                    let note = format!("{who} resolved ({}); {} member(s) still open: {}", ev.name(), o.members.len(), o.members.join(", "));
                    c.call(s, "PATCH", &format!("{INCIDENT_API}/{}", pct(&id)), Some(&json!({ "work_notes": note })))?;
                    let left = o.members.len();
                    st.set_open(name, &key, o);
                    return Ok(format!("{label}: {who} resolved, {left} member(s) still open"));
                }
                c.call(s, "PATCH", &format!("{INCIDENT_API}/{}", pct(&id)), Some(&resolve_body(s, ev)))?;
                st.close(name, &key);
                Ok(format!("resolved {label}"))
            }
            _ => Ok(format!("no open incident for {key}")),
        },
    }
}

// ── the way back: sync tickets ─────────────────────────────────────────

/// An incident's state code in words (the base system's choices).
pub fn state_word_incident(code: &str) -> String {
    match code {
        "1" => "New",
        "2" => "In Progress",
        "3" => "On Hold",
        "6" => "Resolved",
        "7" => "Closed",
        "8" => "Canceled",
        other => return other.to_string(),
    }
    .to_string()
}

/// What ServiceNow says of one ticket now.
#[derive(Debug, Clone, PartialEq)]
pub struct Remote {
    pub number: Option<String>,
    pub state: String,
    pub remote_id: Option<String>,
    /// someone works on it (an incident In Progress / On Hold or assigned,
    /// an alert acknowledged)
    pub worked: bool,
    /// it is done there (an incident Resolved / Closed / Canceled, an alert Closed)
    pub done: bool,
    pub assigned_to: Option<String>,
}

fn field<'a>(r: &'a Value, k: &str) -> (&'a str, &'a str) {
    // sysparm_display_value=all: {value, display_value}; else the plain value
    match &r[k] {
        Value::Object(o) => (o.get("value").and_then(Value::as_str).unwrap_or(""), o.get("display_value").and_then(Value::as_str).unwrap_or("")),
        Value::String(s) => (s.as_str(), s.as_str()),
        _ => ("", ""),
    }
}

/// Read one incident record (`display_value=all`).
pub fn read_incident(r: &Value) -> Remote {
    let (code, shown) = field(r, "state");
    let (_, assigned) = field(r, "assigned_to");
    let state = if shown.is_empty() || shown == code { state_word_incident(code) } else { shown.to_string() };
    let assigned_to = Some(assigned.to_string()).filter(|a| !a.is_empty());
    Remote {
        number: Some(field(r, "number").0.to_string()).filter(|n| !n.is_empty()),
        worked: matches!(code, "2" | "3") || assigned_to.is_some(),
        done: matches!(code, "6" | "7" | "8"),
        state,
        remote_id: None,
        assigned_to,
    }
}

/// Read one em_alert record (`display_value=all`).
pub fn read_alert(r: &Value) -> Remote {
    let (code, shown) = field(r, "state");
    let (ack, _) = field(r, "acknowledged");
    let (_, assigned) = field(r, "assigned_to");
    let (_, incident) = field(r, "incident");
    let mut state = if shown.is_empty() { code.to_string() } else { shown.to_string() };
    if ack == "true" {
        state.push_str(", acknowledged");
    }
    if !incident.is_empty() {
        state.push_str(&format!(", incident {incident}"));
    }
    Remote {
        number: Some(field(r, "number").0.to_string()).filter(|n| !n.is_empty()),
        worked: ack == "true",
        done: code == "Closed" || shown == "Closed",
        state,
        remote_id: Some(field(r, "sys_id").0.to_string()).filter(|n| !n.is_empty()),
        assigned_to: Some(assigned.to_string()).filter(|a| !a.is_empty()),
    }
}

/// Ask ServiceNow for the ticket of one open entry; `Ok(None)` = it has
/// none yet (an event the alert rules did not turn into an alert).
pub(crate) fn fetch(s: &Servicenow, c: &Conn, key: &str, o: &Open) -> Result<Option<Remote>, String> {
    match s.mode {
        SnMode::Incident => {
            let id = o.id.as_deref().ok_or("no incident id kept")?;
            let v = c.call(s, "GET", &format!("{INCIDENT_API}/{}?sysparm_fields=sys_id,number,state,assigned_to,assignment_group&sysparm_display_value=all", pct(id)), None)?;
            Ok(Some(read_incident(&v["result"])))
        }
        SnMode::Event => {
            let q = format!("{ALERT_API}?sysparm_query={}&sysparm_fields=sys_id,number,state,acknowledged,assigned_to,incident,severity&sysparm_display_value=all&sysparm_limit=1", pct(&format!("message_key={key}^ORDERBYDESCsys_created_on")));
            let v = c.call(s, "GET", &q, None)?;
            Ok(v["result"].as_array().and_then(|a| a.first()).map(read_alert))
        }
    }
}

/// One line of `sync tickets`.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct SyncRow {
    pub channel: String,
    pub key: String,
    pub number: Option<String>,
    pub state: Option<String>,
    /// none · acknowledge · would acknowledge · error
    pub action: String,
    pub detail: String,
}

/// The AO side `sync tickets` acknowledges through: by default
/// `aoex-moni acknowledge problem` (`AO_MONI_BIN` names another binary).
pub type Acknowledger<'a> = &'a dyn Fn(&str, &str, &str) -> Result<String, String>;

/// `aoex-moni acknowledge problem --trigger T --asset A --comment C --by servicenow`.
pub fn moni_acknowledge(trigger: &str, asset: &str, comment: &str) -> Result<String, String> {
    let bin = std::env::var("AO_MONI_BIN").ok().filter(|b| !b.trim().is_empty()).unwrap_or_else(|| "aoex-moni".into());
    let out = std::process::Command::new(&bin)
        .args(["acknowledge", "problem", "--trigger", trigger, "--asset", asset, "--comment", comment, "--by", ACCOUNT])
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("{bin}: {e}"))?;
    let said = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)).trim().to_string();
    if out.status.success() {
        Ok(said)
    } else if said.contains("already acknowledged") {
        Ok("already acknowledged".into())
    } else {
        Err(if said.is_empty() { format!("{bin}: exit {}", out.status) } else { said })
    }
}

/// THE WAY BACK for every open ServiceNow ticket of the state (of one
/// channel, or all): its number and state are kept, and a ticket someone
/// works on or finished acknowledges the AO problem(s) it stands for —
/// once. `dry_run`: ServiceNow is read, nothing acknowledged, nothing kept.
pub fn sync(cfg: &crate::Config, only: Option<&str>, st: &mut State, dry_run: bool, ack: Acknowledger<'_>) -> Vec<SyncRow> {
    let mut rows = Vec::new();
    for (name, ch) in &cfg.channel {
        let crate::Channel::Servicenow(s) = ch else { continue };
        if only.is_some_and(|o| o != name) {
            continue;
        }
        let prefix = format!("{name}|");
        let keys: Vec<String> = st.open.keys().filter_map(|k| k.strip_prefix(&prefix).map(str::to_string)).collect();
        if keys.is_empty() {
            continue;
        }
        let c = match connect(s) {
            Ok(c) => c,
            Err(e) => {
                rows.push(SyncRow { channel: name.clone(), key: "*".into(), number: None, state: None, action: "error".into(), detail: e });
                continue;
            }
        };
        for key in keys {
            let Some(mut o) = st.open_of(name, &key).cloned() else { continue };
            let row = |o: &Open, action: &str, detail: String| SyncRow { channel: name.clone(), key: key.clone(), number: o.number.clone(), state: o.remote_state.clone(), action: action.into(), detail };
            let r = match fetch(s, &c, &key, &o) {
                Ok(Some(r)) => r,
                Ok(None) => {
                    rows.push(row(&o, "none", "no alert in ServiceNow yet (the alert rules have not made one of the event)".into()));
                    continue;
                }
                Err(e) => {
                    rows.push(row(&o, "error", e));
                    continue;
                }
            };
            o.number = r.number.clone().or(o.number);
            o.remote_state = Some(r.state.clone());
            o.remote_id = r.remote_id.clone().or(o.remote_id);
            let due = (r.worked || r.done) && o.synced.as_deref() != Some("acknowledged");
            if !due {
                let why = if o.synced.is_some() { "acknowledged in AO already" } else { "nobody works on it in ServiceNow yet" };
                if !dry_run {
                    st.set_open(name, &key, o.clone());
                }
                rows.push(row(&o, "none", why.into()));
                continue;
            }
            let comment = format!(
                "ServiceNow {}: {}{}",
                o.number.as_deref().unwrap_or("ticket"),
                r.state,
                r.assigned_to.as_ref().map(|a| format!(" (assigned to {a})")).unwrap_or_default()
            ) + if r.done { " — done in ServiceNow; the AO problem resolves when its check recovers" } else { "" };
            let problems: Vec<(String, String)> = o.members.iter().filter_map(|m| m.split_once('/').map(|(t, a)| (t.to_string(), a.to_string()))).collect();
            if problems.is_empty() {
                rows.push(row(&o, "none", "the ticket names no AO problem (trigger/asset)".into()));
                if !dry_run {
                    st.set_open(name, &key, o);
                }
                continue;
            }
            if dry_run {
                rows.push(row(&o, "would acknowledge", format!("{} — {comment}", problems.iter().map(|(t, a)| format!("{t}/{a}")).collect::<Vec<_>>().join(", "))));
                continue;
            }
            let mut errs = Vec::new();
            for (t, a) in &problems {
                if let Err(e) = ack(t, a, &comment) {
                    errs.push(format!("{t}/{a}: {e}"));
                }
            }
            if errs.is_empty() {
                o.synced = Some("acknowledged".into());
                st.set_open(name, &key, o.clone());
                rows.push(row(&o, "acknowledge", comment));
            } else {
                st.set_open(name, &key, o.clone());
                rows.push(row(&o, "error", errs.join("; ")));
            }
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::channels::{send_with, Channel};
    use crate::testkit::Mock;
    use crate::Config;

    fn fixture(name: &str) -> String {
        std::fs::read_to_string(format!("{}/tests/fixtures/servicenow/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
    }

    fn sn(url: &str, mode: SnMode) -> Servicenow {
        Servicenow { instance: Some(url.into()), mode, username: Some("ao.integration".into()), password: Some("env:AO_NOTIFY_TEST_SN".into()), retries: Some(0), timeout_secs: Some(5), ..Default::default() }
    }

    fn opened(asset: &str) -> Event {
        Event::new("moni", "problem.opened", Severity::Critical, &format!("disk full on {asset}")).field("trigger", "disk").field("asset", asset)
    }

    #[test]
    fn the_mapping_has_working_defaults_and_overrides() {
        let s = Servicenow::default();
        assert_eq!([Severity::Critical, Severity::Error, Severity::Warning, Severity::Info].map(|x| s.em_severity(x)), [1, 2, 4, 5]);
        assert_eq!(s.impact_urgency_of(Severity::Error), (1, 2));
        assert_eq!(s.group_of(&opened("h1")), None, "no group: the instance's assignment rules decide");
        let c = Config::parse("[channel.sn]\nkind = \"servicenow\"\ninstance = \"acme.service-now.com\"\nusername = \"u\"\npassword = \"env:P\"\nassignment_group = \"Service Desk\"\nassignment_groups = { moni = \"Monitoring\" }\nseverity = { warning = 3 }\nimpact_urgency = { info = [2, 3] }\n").unwrap();
        let Channel::Servicenow(s) = &c.channel["sn"] else { panic!() };
        assert_eq!(s.em_severity(Severity::Warning), 3);
        assert_eq!(s.impact_urgency_of(Severity::Info), (2, 3));
        assert_eq!(s.group_of(&opened("h1")).as_deref(), Some("Monitoring"));
        assert_eq!(s.group_of(&Event::new("wfen", "run.failed", Severity::Error, "x")).as_deref(), Some("Service Desk"));
        assert_eq!(c.channel["sn"].target(), "event management https://acme.service-now.com/…");
    }

    #[test]
    fn plain_secrets_bad_mappings_and_missing_pieces_are_refused() {
        let e = Config::parse("[channel.sn]\nkind = \"servicenow\"\ninstance = \"a\"\nusername = \"u\"\npassword = \"hunter2\"\n").unwrap_err();
        assert!(e.contains("password is a secret"), "{e}");
        let e = Config::parse("[channel.sn]\nkind = \"servicenow\"\n").unwrap_err();
        assert!(e.contains("`instance`") && e.contains("no credentials"), "{e}");
        let e = Config::parse("[channel.sn]\nkind = \"servicenow\"\ninstance = \"a\"\ntoken = \"env:T\"\nseverity = { fatal = 1, critical = 9 }\nimpact_urgency = { error = [0, 2] }\n").unwrap_err();
        assert!(e.contains("severity.fatal") && e.contains("severity.critical = 9") && e.contains("impact_urgency.error"), "{e}");
        let e = Config::parse("[channel.sn]\nkind = \"servicenow\"\nconnection = \"../x\"\n").unwrap_err();
        assert!(e.contains("not a path"), "{e}");
        let e = Config::parse("[channel.sn]\nkind = \"servicenow\"\ninstance = \"a\"\ntoken = \"env:T\"\nmode = \"problem\"\n").unwrap_err();
        assert!(e.contains("unknown variant `problem`"), "{e}");
    }

    #[test]
    fn event_mode_sends_the_event_and_clears_it_on_the_resolution() {
        let m = Mock::start(vec![(200, fixture("em-jsonv2.json"))]);
        std::env::set_var("AO_NOTIFY_TEST_SN", "pw-1");
        let c = Channel::Servicenow(sn(&m.base(), SnMode::Event));
        let mut st = State::default();
        let ev = opened("linux#h1").link("https://ao/moni");
        assert_eq!(send_with(&c, "sn", &ev, &mut st).unwrap(), "event sent (message_key moni.problem:disk/linux#h1, 1 member(s))");
        let g = m.last();
        assert_eq!((g.method.as_str(), g.path.as_str()), ("POST", EVENT_API));
        assert_eq!(g.header("authorization"), Some(format!("Basic {}", b64(b"ao.integration:pw-1")).as_str()));
        let r = &g.json()["records"][0];
        assert_eq!((r["source"].as_str(), r["event_class"].as_str(), r["severity"].as_str(), r["node"].as_str(), r["metric_name"].as_str()), (Some("AO"), Some("AO moni"), Some("1"), Some("h1"), Some("disk")));
        assert_eq!(r["message_key"], "moni.problem:disk/linux#h1");
        let info: Value = serde_json::from_str(r["additional_info"].as_str().unwrap()).unwrap();
        assert_eq!((info["ao_link"].as_str(), info["asset"].as_str()), (Some("https://ao/moni"), Some("linux#h1")));
        let done = Event::new("moni", "problem.resolved", Severity::Info, "disk ok").field("trigger", "disk").field("asset", "linux#h1");
        assert_eq!(send_with(&c, "sn", &done, &mut st).unwrap(), "cleared moni.problem:disk/linux#h1");
        assert_eq!(m.last().json()["records"][0]["severity"], "0", "a resolution clears");
        assert!(st.open.is_empty());
        // never a secret in a request body or the state
        assert!(m.requests().iter().all(|r| !r.body.contains("pw-1")));
    }

    #[test]
    fn incident_mode_opens_once_notes_repeats_and_resolves() {
        let m = Mock::start(vec![
            (200, fixture("incident-query-empty.json")),
            (201, fixture("incident-create.json")),
            (200, fixture("incident-create.json")),
            (200, fixture("incident-resolved.json")),
        ]);
        std::env::set_var("AO_NOTIFY_TEST_SN", "pw-1");
        let mut s = sn(&m.base(), SnMode::Incident);
        s.assignment_groups.insert("moni".into(), "Monitoring".into());
        s.caller = Some("ao.integration".into());
        let c = Channel::Servicenow(s);
        let mut st = State::default();
        assert_eq!(send_with(&c, "sn", &opened("h1"), &mut st).unwrap(), "opened INC0010042");
        let reqs = m.requests();
        assert_eq!(reqs[0].method, "GET");
        assert!(reqs[0].path.starts_with("/api/now/table/incident?sysparm_query=correlation_id%3Dmoni.problem%3Adisk%2Fh1%5Eactive%3Dtrue"), "{}", reqs[0].path);
        let b = reqs[1].json();
        assert_eq!((b["impact"].as_str(), b["urgency"].as_str(), b["assignment_group"].as_str(), b["caller_id"].as_str(), b["correlation_id"].as_str()), (Some("1"), Some("1"), Some("Monitoring"), Some("ao.integration"), Some("moni.problem:disk/h1")));
        assert_eq!(b["short_description"], "[AO moni.problem.opened] disk full on h1");
        let o = st.open_of("sn", "moni.problem:disk/h1").unwrap();
        assert_eq!((o.number.as_deref(), o.remote_state.as_deref()), (Some("INC0010042"), Some("New")));
        assert_eq!(send_with(&c, "sn", &opened("h1"), &mut st).unwrap(), "updated INC0010042 for moni.problem:disk/h1 (1 member(s))");
        let g = m.last();
        assert_eq!((g.method.as_str(), g.path.as_str()), ("PATCH", "/api/now/table/incident/9d385017c611228701d22104cc95c371"));
        assert!(g.json()["work_notes"].as_str().unwrap().starts_with("again:"));
        let done = Event::new("moni", "problem.resolved", Severity::Info, "disk ok").field("trigger", "disk").field("asset", "h1");
        assert_eq!(send_with(&c, "sn", &done, &mut st).unwrap(), "resolved INC0010042");
        let g = m.last();
        assert_eq!((g.json()["state"].as_str(), g.json()["close_code"].as_str()), (Some("6"), Some(DEFAULT_CLOSE_CODE)));
        assert_eq!(m.requests().iter().filter(|r| r.method == "POST").count(), 1, "ONE incident");
    }

    #[test]
    fn a_lost_state_finds_the_open_incident_instead_of_a_second_one() {
        let m = Mock::start(vec![(200, fixture("incident-query-found.json")), (200, fixture("incident-create.json"))]);
        std::env::set_var("AO_NOTIFY_TEST_SN", "pw-1");
        let c = Channel::Servicenow(sn(&m.base(), SnMode::Incident));
        let mut st = State::default();
        assert_eq!(send_with(&c, "sn", &opened("h1"), &mut st).unwrap(), "found open INC0010042");
        assert!(m.requests().iter().all(|r| r.method != "POST"));
    }

    #[test]
    fn no_loop_and_errors_are_said() {
        let m = Mock::start(vec![(401, fixture("error-401.json"))]);
        std::env::set_var("AO_NOTIFY_TEST_SN", "pw-1");
        let c = Channel::Servicenow(sn(&m.base(), SnMode::Event));
        let mut st = State::default();
        let back = Event::new("moni", "problem.acknowledged", Severity::Critical, "x").field("trigger", "disk").field("asset", "h1").field("by", ACCOUNT);
        assert!(send_with(&c, "sn", &back, &mut st).unwrap().starts_with("not sent"));
        assert!(send_with(&c, "sn", &Event::new("servicenow", "x", Severity::Info, "x"), &mut st).unwrap().starts_with("not sent"));
        assert!(m.requests().is_empty());
        let e = send_with(&c, "sn", &opened("h1"), &mut st).unwrap_err();
        assert!(e.contains("http 401") && e.contains("User Not Authenticated"), "{e}");
        assert!(st.open.is_empty(), "a failed send keeps nothing open");
        std::env::remove_var("AO_NOTIFY_TEST_SN_UNSET");
        let mut s = sn(&m.base(), SnMode::Event);
        s.password = Some("env:AO_NOTIFY_TEST_SN_UNSET".into());
        let e = send_with(&Channel::Servicenow(s), "sn", &opened("h1"), &mut st).unwrap_err();
        assert!(e.contains("AO_NOTIFY_TEST_SN_UNSET") && e.contains("not set"), "{e}");
    }

    #[test]
    fn the_preview_is_the_payload_without_a_secret() {
        let s = Servicenow { instance: Some("acme.service-now.com".into()), username: Some("u".into()), password: Some("env:P".into()), ..Default::default() };
        let p = preview(&s, &opened("h1"));
        assert_eq!((p["method"].as_str(), p["url"].as_str()), (Some("POST"), Some("https://acme.service-now.com/api/global/em/jsonv2")));
        assert_eq!(p["body"]["records"][0]["severity"], "1");
        assert!(!p.to_string().contains("env:P"));
        let s = Servicenow { mode: SnMode::Incident, ..s };
        let done = Event::new("moni", "problem.resolved", Severity::Info, "ok").field("trigger", "disk").field("asset", "h1");
        assert_eq!(preview(&s, &done)["method"], "PATCH");
    }

    #[test]
    fn the_records_read_back_as_number_and_state() {
        let v: Value = serde_json::from_str(&fixture("incident-get-inprogress.json")).unwrap();
        let r = read_incident(&v["result"]);
        assert_eq!((r.number.as_deref(), r.state.as_str(), r.worked, r.done, r.assigned_to.as_deref()), (Some("INC0010042"), "In Progress", true, false, Some("Beth Anglin")));
        let v: Value = serde_json::from_str(&fixture("em-alert-acked.json")).unwrap();
        let r = read_alert(&v["result"][0]);
        assert_eq!((r.number.as_deref(), r.worked, r.done, r.remote_id.as_deref()), (Some("Alert0010023"), true, false, Some("46d0f8c0db1033004a5a5e2b4b961903")));
        assert_eq!(r.state, "Open, acknowledged, incident INC0010043");
        let v: Value = serde_json::from_str(&fixture("em-alert-open.json")).unwrap();
        assert!(!read_alert(&v["result"][0]).worked);
    }

    // tests: sync tickets
    #[test]
    fn sync_acknowledges_the_ao_problem_once_and_keeps_number_and_state() {
        let m = Mock::start(vec![(200, fixture("incident-get-new.json")), (200, fixture("incident-get-inprogress.json"))]);
        std::env::set_var("AO_NOTIFY_TEST_SN", "pw-1");
        let mut cfg = Config::default();
        cfg.channel.insert("sn".into(), Channel::Servicenow(sn(&m.base(), SnMode::Incident)));
        let mut st = State::default();
        st.set_open("sn", "moni.problem:disk/h1", Open { severity: Severity::Critical, id: Some("9d385017c611228701d22104cc95c371".into()), members: vec!["disk/h1".into()], number: Some("INC0010042".into()), ..Default::default() });
        let acks = std::cell::RefCell::new(Vec::new());
        let ack = |t: &str, a: &str, c: &str| {
            acks.borrow_mut().push(format!("{t}|{a}|{c}"));
            Ok("ok".to_string())
        };
        let rows = sync(&cfg, None, &mut st, false, &ack);
        assert_eq!((rows[0].action.as_str(), rows[0].state.as_deref()), ("none", Some("New")));
        assert!(acks.borrow().is_empty(), "a New incident nobody works on acknowledges nothing");
        let rows = sync(&cfg, None, &mut st, true, &ack);
        assert_eq!(rows[0].action, "would acknowledge");
        assert!(acks.borrow().is_empty(), "the dry run acknowledges nothing");
        let rows = sync(&cfg, None, &mut st, false, &ack);
        assert_eq!(rows[0].action, "acknowledge");
        assert_eq!(acks.borrow().as_slice(), ["disk|h1|ServiceNow INC0010042: In Progress (assigned to Beth Anglin)"]);
        let rows = sync(&cfg, Some("sn"), &mut st, false, &ack);
        assert_eq!((rows[0].action.as_str(), rows[0].detail.as_str()), ("none", "acknowledged in AO already"));
        assert_eq!(acks.borrow().len(), 1, "once");
        assert_eq!(st.open_of("sn", "moni.problem:disk/h1").unwrap().remote_state.as_deref(), Some("In Progress"));
        let req = &m.requests()[0];
        assert!(req.path.starts_with("/api/now/table/incident/9d385017c611228701d22104cc95c371?sysparm_fields=") && req.path.contains("sysparm_display_value=all"), "{}", req.path);
        assert!(sync(&cfg, Some("other"), &mut st, false, &ack).is_empty());
    }

    // tests: sync tickets
    #[test]
    fn sync_reads_the_alert_of_an_event_and_says_a_refused_acknowledgement() {
        let m = Mock::start(vec![(200, fixture("em-alert-acked.json"))]);
        std::env::set_var("AO_NOTIFY_TEST_SN", "pw-1");
        let mut cfg = Config::default();
        cfg.channel.insert("sn".into(), Channel::Servicenow(sn(&m.base(), SnMode::Event)));
        let mut st = State::default();
        st.set_open("sn", "moni.problem:disk/h1", Open { severity: Severity::Critical, members: vec!["disk/h1".into()], ..Default::default() });
        let ack = |_: &str, _: &str, _: &str| Err::<String, String>("no open problem for trigger disk on asset h1".into());
        let rows = sync(&cfg, None, &mut st, false, &ack);
        assert_eq!((rows[0].action.as_str(), rows[0].number.as_deref()), ("error", Some("Alert0010023")));
        assert!(rows[0].detail.contains("no open problem"), "{}", rows[0].detail);
        let o = st.open_of("sn", "moni.problem:disk/h1").unwrap();
        assert_eq!((o.remote_id.as_deref(), o.synced.as_deref()), (Some("46d0f8c0db1033004a5a5e2b4b961903"), None), "tried again next time");
        assert!(m.requests()[0].path.contains("message_key%3Dmoni.problem%3Adisk%2Fh1"));
    }

    #[test]
    fn a_prvd_connection_gives_instance_and_credentials() {
        let d = tempfile::tempdir().unwrap();
        let m = Mock::start(vec![(200, fixture("em-jsonv2.json"))]);
        let dir = d.path().join("config").join("connections").join("servicenow");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(d.path().join("pw"), "pw-file\n").unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(d.path().join("pw"), std::fs::Permissions::from_mode(0o600)).unwrap();
        std::fs::write(dir.join("prod.yaml"), format!("# a prvd connection\ninstance_url: {}\nauth_method: basic\nuser: ao.mon\npassword_file: {}\n", m.base(), d.path().join("pw").display())).unwrap();
        let s = Servicenow { connection: Some("prod".into()), retries: Some(0), ..Default::default() };
        assert!(s.problems().is_empty(), "{:?}", s.problems());
        let c = connect_in(&s, d.path()).unwrap();
        assert!(!format!("{c:?}").contains("pw-file"), "a Conn never prints its secret");
        c.call(&s, "POST", EVENT_API, Some(&json!({ "records": [] }))).unwrap();
        assert_eq!(m.last().header("authorization"), Some(format!("Basic {}", b64(b"ao.mon:pw-file")).as_str()));
        std::fs::write(dir.join("bad.yaml"), "instance_url: x\nuser: u\npassword: plain\n").unwrap();
        let e = connect_in(&Servicenow { connection: Some("bad".into()), ..Default::default() }, d.path()).unwrap_err();
        assert!(e.contains("secret in plain text"), "{e}");
        let e = connect_in(&Servicenow { connection: Some("none".into()), ..Default::default() }, d.path()).unwrap_err();
        assert!(e.contains("no file"), "{e}");
    }
}
