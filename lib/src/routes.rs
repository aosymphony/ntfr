//! ROUTES PER FAMILY (user-approved 2026-10-31).
//!
//! A route sends the events it selects to channels:
//!
//! ```toml
//! [[route]]
//! name = "failures"                 # what a family's route of the same name replaces
//! events = ["run.failed", "sla.breach", "moni.problem.*"]
//! min_severity = "warning"          # info | warning | error | critical
//! runs = ["nightly-*"]              # globs over the event's fields run,
//! commands = ["prot backup*"]       #   command and card — each list, when
//! cards = ["backup-*"]              #   given, must match
//! when = "out-of-hours"             # always (default) | in-hours | out-of-hours
//! calendar = "office"               # the calendar `when` reads (default office)
//! throttle = "5m"                   # at most one message per key per 5 minutes
//! throttle_key = ["run"]            # the fields of the key (default: event + subject)
//! channels = ["oncall-pd", "ops-mail"]
//! mail_min_severity = "critical"    # its smtp channels only from here on
//! mail_every = "1h"                 # at most one mail per cause and hour, the
//!                                   #   rest together when the hour is over
//! channel_kinds = ["alertmanager"]  # and every channel of these kinds the
//!                                   #   central file has (none: nowhere, no problem)
//! ```
//!
//! THE SHIPPED ROUTES ([`builtin_routes`]) join family ao's layer unless the
//! central file has a route of the same name; a family's file replaces one
//! by name or switches it off (`off = true`). `migr-alertmanager` sends
//! every `migr.*` event, `hlth-alertmanager` every `hlth.*` event, to every
//! `alertmanager` channel there is, `moni-servicenow`, `moni-jira-sm`, `moni-jira` and `moni-bmc` every `moni.problem.*`
//! event to every channel of that kind — none configured, they send nowhere
//! and say nothing. `hlth-admission` sends every `hlth.admission.*` event (a
//! node takes no new work) to every channel there is, of every kind; by mail
//! only what is critical, and at most one mail per cause and hour.
//!
//! An event pattern is a glob over the event's full name (`wfen.run.failed`)
//! or its kind (`run.failed`); a standard event ([`crate::STANDARD_EVENTS`])
//! stands for the kinds the families raise for it (`sla.breach` =
//! `sla.breached`, `sla.missed`).
//!
//! THE LAYERS (the Configuration window's precedence): family ao's routes
//! (`$AO_HOME/config/ntfr/notify.toml`) < the product the event is for (its
//! `family` field, when another family raised it — wfen running a prot card)
//! < the family that raised it (`$AO_HOME/config/<family>/notify.toml`). A
//! higher layer's route of the same `name` REPLACES the lower one's, `off =
//! true` switches it off; for an event, the HIGHEST layer with a matching
//! route decides; an ao route with `forced = true` applies whatever the
//! layers above say, and cannot be replaced or switched off.
//!
//! A resolution (`Action::Resolve`) passes the time window and the throttle:
//! what was opened is always closed.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Datelike, Timelike, Utc};
use serde::Deserialize;

use crate::state::{self, State};
use crate::{family_routes_path, Action, Config, Delivery, Event, Severity, STANDARD_EVENTS};

/// `always | in-hours | out-of-hours`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum When {
    #[default]
    Always,
    InHours,
    OutOfHours,
}

impl When {
    pub fn word(self) -> &'static str {
        match self {
            When::Always => "always",
            When::InHours => "in-hours",
            When::OutOfHours => "out-of-hours",
        }
    }
}

/// The calendar a route reads when it has no `calendar`.
pub const DEFAULT_CALENDAR: &str = "office";

/// Which events go to which channels.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Route {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub events: Vec<String>,
    #[serde(default)]
    pub min_severity: Severity,
    #[serde(default)]
    pub channels: Vec<String>,
    #[serde(default)]
    pub runs: Vec<String>,
    #[serde(default)]
    pub commands: Vec<String>,
    #[serde(default)]
    pub cards: Vec<String>,
    #[serde(default)]
    pub when: When,
    #[serde(default)]
    pub calendar: Option<String>,
    #[serde(default)]
    pub throttle: Option<String>,
    #[serde(default)]
    pub throttle_key: Vec<String>,
    /// family ao only: no family can replace it or switch it off
    #[serde(default)]
    pub forced: bool,
    /// a family's: switch off the lower layer's route of this `name`
    #[serde(default)]
    pub off: bool,
    /// every channel of these kinds (`alertmanager`, `pagerduty`, …) the
    /// central file has, besides `channels`; none of them configured is no
    /// problem — the route then sends nowhere
    #[serde(default)]
    pub channel_kinds: Vec<String>,
    /// the channels a delivery of this route that FAILED goes to instead
    /// (once per notification; the failed delivery is still reported)
    #[serde(default)]
    pub fallback: Vec<String>,
    /// an escalation policy of the central file ([`crate::rota`]): level 0
    /// (the person on duty) is told at once, a notice is kept open, and
    /// `aoex ntfr escalate notices` tells the next levels while nobody
    /// acknowledges
    #[serde(default)]
    pub escalation: Option<String>,
    /// the PEOPLE a mail goes to: fields of the event that name accounts
    /// (`requester`, `assignee`, `approvers`; several accounts in one field
    /// are comma-separated). The route's smtp channels send one mail to each
    /// account's own address, which the account plane gives, instead of to
    /// the channel's `to`; its other channels are sent to as ever. An address
    /// is never kept in the state, the delivery log or an answer.
    #[serde(default)]
    pub to: Vec<String>,
    /// the message template of everything this route sends ([`crate::template`])
    #[serde(default)]
    pub template: Option<String>,
    /// gather the events of this window into one message (`15m`; [`crate::digest`])
    #[serde(default)]
    pub digest: Option<String>,
    /// gather the events with the same values of these fields into one
    /// message per group ([`crate::digest`])
    #[serde(default)]
    pub group_by: Vec<String>,
    /// how long a group gathers (default 30s)
    #[serde(default)]
    pub group_wait: Option<String>,
    /// MAIL ONLY FROM THIS SEVERITY ON; the route's other channels are told
    /// from `min_severity` on. A resolution is mailed when what it ends was.
    #[serde(default)]
    pub mail_min_severity: Option<Severity>,
    /// at most one mail per cause (the event's dedup key) in this window
    /// (`1h`): the first news at once, the rest in one mail when the window
    /// is over ([`crate::digest`])
    #[serde(default)]
    pub mail_every: Option<String>,
    /// what a silence, a maintenance window, an inhibiting alert or the
    /// route's hours held back is told when that is over and nobody said it
    /// ended ([`crate::later`])
    #[serde(default)]
    pub later: bool,
    /// THE RUNBOOK of what this route tells about: an http(s) link every
    /// notification of the route carries as its field `runbook` (a mail's
    /// and a chat line's body, a template's `fields.runbook`). `{name}` in
    /// it is the event's field of that name, `{source}` and `{kind}` the
    /// event's own ([`runbook_link`]).
    #[serde(default)]
    pub runbook: Option<String>,
}

/// A route's runbook link for one event: every `{name}` replaced by the
/// event's field of that name (`{source}`, `{kind}`: the event's family and
/// what happened), percent-encoded; a field the event does not carry is
/// empty.
pub fn runbook_link(pattern: &str, ev: &Event) -> String {
    let mut out = String::new();
    let mut rest = pattern;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        match rest[i + 1..].find('}') {
            Some(j) => {
                let name = &rest[i + 1..i + 1 + j];
                let v = match name {
                    "source" => ev.source.as_str(),
                    "kind" => ev.kind.as_str(),
                    n => ev.fields.get(n).map(String::as_str).unwrap_or(""),
                };
                for b in v.bytes() {
                    if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
                        out.push(b as char);
                    } else {
                        out.push_str(&format!("%{b:02X}"));
                    }
                }
                rest = &rest[i + j + 2..];
            }
            None => {
                out.push_str(&rest[i..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

/// What is wrong with a route's `runbook`: it is a link a person opens from
/// a phone — http(s), no blanks, every `{` closed.
fn runbook_problem(link: &str) -> Option<String> {
    let l = link.trim();
    if !(l.starts_with("https://") || l.starts_with("http://")) || l.len() < 9 {
        return Some(format!("`runbook = \"{link}\"` is no http(s) link"));
    }
    if l.contains(char::is_whitespace) {
        return Some(format!("`runbook = \"{link}\"` has a blank in it"));
    }
    if l.matches('{').count() != l.matches('}').count() {
        return Some(format!("`runbook = \"{link}\"`: a `{{name}}` is not closed"));
    }
    None
}

/// The channel kinds a route's `channel_kinds` may name.
pub const CHANNEL_KINDS: &[&str] = &["smtp", "webhook", "chat", "slack", "teams", "mattermost", "matrix", "pagerduty", "opsgenie", "alertmanager", "twilio", "sns", "ntfy", "gotify", "google-chat", "rocketchat", "discord", "telegram", "splunk-oncall", "splunk-hec", "syslog", "snmp", "broker", "icsf", "servicenow", "jira-sm", "jira", "bmc"];

/// THE ROUTES THE NOTIFIER SHIPS: they join family ao's layer unless the
/// central file has a route of the same name, and a family's file replaces
/// or switches one off by name.
///
/// - `migr-alertmanager`: every `migr.*` event to every `alertmanager`
///   channel of the central file (the migration family's events in
///   Prometheus Alertmanager; none configured = nowhere, silently).
/// - `hlth-alertmanager`: every `hlth.*` event — both scopes, AO health
///   (`hlth.ao.check.*`) and provider health (`hlth.provider.check.*`); a
///   family file splits them by those names (a health check turned warn
///   or fail, its recovery) the same way.
/// - `moni-servicenow`, `moni-jira-sm`, `moni-jira`, `moni-bmc`: every `moni.problem.*`
///   event (opened, escalated, acknowledged, resolved) to every channel of
///   that kind of the central file (moni's problems as tickets; none
///   configured = nowhere, silently — no write without a channel).
/// - `hlth-admission`: every `hlth.admission.*` event (a node takes no new
///   work, or a file system nears the limit at which it stops) to EVERY
///   channel of the central file, whatever its kind: the work of a node
///   stands still, so whoever can be told is told. By mail only what is
///   critical, its end when its beginning was mailed, and at most one mail
///   per cause and hour, the rest together.
pub fn builtin_routes() -> Vec<Route> {
    let mut routes: Vec<Route> = ["migr", "hlth"]
        .into_iter()
        .map(|f| Route {
            name: Some(format!("{f}-alertmanager")),
            events: vec![format!("{f}.*")],
            channel_kinds: vec!["alertmanager".into()],
            ..Default::default()
        })
        .collect();
    routes.extend(["servicenow", "jira-sm", "jira", "bmc"].map(|kind| Route {
        name: Some(format!("moni-{kind}")),
        events: vec!["moni.problem.*".into()],
        channel_kinds: vec![kind.into()],
        ..Default::default()
    }));
    routes.push(Route {
        name: Some("hlth-admission".into()),
        events: vec!["hlth.admission.*".into()],
        channel_kinds: crate::channels::KINDS.split(" | ").map(str::to_string).collect(),
        mail_min_severity: Some(Severity::Critical),
        mail_every: Some("1h".into()),
        ..Default::default()
    });
    routes
}

/// Family ao's layer: the central file's routes, then the shipped ones it
/// does not name.
pub fn defaults_layer(cfg_routes: &[Route]) -> Vec<Route> {
    let mut out = cfg_routes.to_vec();
    for b in builtin_routes() {
        if !cfg_routes.iter().any(|r| r.name.is_some() && r.name == b.name) {
            out.push(b);
        }
    }
    out
}

/// A glob: `*` any run of characters, `?` one.
pub fn glob(pattern: &str, s: &str) -> bool {
    let (p, t): (Vec<char>, Vec<char>) = (pattern.chars().collect(), s.chars().collect());
    let (mut pi, mut ti, mut star, mut mark) = (0usize, 0usize, None::<usize>, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = ti;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// Does an event pattern select the event `source.kind`?
pub fn event_matches(pattern: &str, source: &str, kind: &str) -> bool {
    let p = pattern.trim();
    if p == "*" {
        return true;
    }
    // a family that was renamed: the event's and the pattern's family part are its name of today
    let source = crate::renamed_families::current(source);
    let p = &*crate::renamed_families::current_prefix(p);
    let full = format!("{source}.{kind}");
    // a standard event's kind, of every family or written with its one
    let standard = |kinds: &[&str]| kinds.contains(&kind) || kinds.contains(&full.as_str());
    if glob(p, &full) || glob(p, kind) {
        return true;
    }
    // a standard event, bare or with its family
    let (fam, bare) = match p.split_once('.') {
        Some((f, rest)) if f == source && STANDARD_EVENTS.iter().any(|(n, _, _)| *n == rest) => (Some(f), rest),
        _ => (None, p),
    };
    let _ = fam;
    STANDARD_EVENTS.iter().any(|(n, kinds, _)| *n == bare && standard(kinds))
}

/// A resolution goes where its trigger went: a pattern of the same stem
/// (`run.failed` for `run.recovered`, `moni.problem.opened` for
/// `moni.problem.resolved`).
fn same_stem(pattern: &str, ev: &Event) -> bool {
    let p = pattern.trim();
    let bare = p.strip_prefix(&format!("{}.", ev.source)).unwrap_or(p);
    bare.rsplit_once('.').is_some_and(|(stem, _)| stem == ev.stem())
}

/// The older form: `*`, `prefix.*` or the exact name.
pub fn pattern_matches(pattern: &str, name: &str) -> bool {
    match name.split_once('.') {
        Some((s, k)) => event_matches(pattern, s, k),
        None => glob(pattern.trim(), name),
    }
}

impl Route {
    /// The channels it sends to in `cfg`: `channels`, then every channel of
    /// a `channel_kinds` kind (by name), each once.
    pub fn channels_in(&self, cfg: &Config) -> Vec<String> {
        let mut out = self.channels.clone();
        for (n, c) in &cfg.channel {
            if self.channel_kinds.iter().any(|k| k == c.kind()) && !out.contains(n) {
                out.push(n.clone());
            }
        }
        out
    }

    /// `a, b, kind:alertmanager` — what it names, for a listing.
    pub fn targets_text(&self) -> String {
        let t = self.channels.iter().cloned().chain(self.channel_kinds.iter().map(|k| format!("kind:{k}"))).collect::<Vec<_>>().join(", ");
        if self.to.is_empty() {
            t
        } else {
            format!("{t} (mail to its {})", self.to.join(", "))
        }
    }

    /// `name`, else `#<n>` (its place in its file, from 1)
    pub fn label(&self, index: usize) -> String {
        self.name.clone().unwrap_or_else(|| format!("#{}", index + 1))
    }

    /// The accounts the event's `to` fields name, each once.
    pub fn accounts_in(&self, ev: &Event) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for a in self.to.iter().filter_map(|f| ev.fields.get(f)).flat_map(|v| v.split(',')).map(str::trim).filter(|a| !a.is_empty()) {
            if !out.iter().any(|x| x.eq_ignore_ascii_case(a)) {
                out.push(a.to_string());
            }
        }
        out
    }

    /// Event, severity and the name globs (the window and the throttle are
    /// the dispatcher's).
    pub fn matches(&self, ev: &Event) -> bool {
        if self.off || ev.severity < self.min_severity && ev.action != Action::Resolve {
            return false;
        }
        if !self.events.iter().any(|p| event_matches(p, &ev.source, &ev.kind) || ev.action == Action::Resolve && same_stem(p, ev)) {
            return false;
        }
        let globs = |pats: &[String], field: &str| pats.is_empty() || ev.fields.get(field).is_some_and(|v| pats.iter().any(|p| glob(p, v)));
        globs(&self.runs, "run") && globs(&self.commands, "command") && globs(&self.cards, "card")
    }

    /// The throttle window in seconds.
    pub fn throttle_secs(&self) -> Result<Option<i64>, String> {
        self.throttle.as_deref().map(duration_secs).transpose()
    }

    /// The window of `mail_every` in seconds (0: every mail at once).
    pub fn mail_secs(&self) -> Result<i64, String> {
        self.mail_every.as_deref().map_or(Ok(0), |d| duration_secs(d).map_err(|e| e.replace("throttle", "mail_every")))
    }

    /// Does the route hold mail back that its other channels are sent?
    pub fn holds_mail(&self) -> bool {
        self.mail_min_severity.is_some() || self.mail_every.is_some()
    }

    /// The key the throttle counts per: the `throttle_key` fields' values,
    /// else the event's name and subject.
    pub fn throttle_key_of(&self, ev: &Event) -> String {
        if self.throttle_key.is_empty() {
            return format!("{}:{}", ev.name(), ev.subject());
        }
        self.throttle_key.iter().map(|f| format!("{f}={}", ev.fields.get(f).map(String::as_str).unwrap_or(""))).collect::<Vec<_>>().join(",")
    }
}

/// `30s | 5m | 2h | 1d` (a bare number is seconds)
pub fn duration_secs(s: &str) -> Result<i64, String> {
    let t = s.trim();
    let (n, unit) = t.split_at(t.find(|c: char| !c.is_ascii_digit()).unwrap_or(t.len()));
    let n: i64 = n.parse().map_err(|_| format!("throttle `{s}`: a number and s | m | h | d (5m)"))?;
    let m = match unit {
        "" | "s" => 1,
        "m" => 60,
        "h" => 3600,
        "d" => 86_400,
        _ => return Err(format!("throttle `{s}`: a number and s | m | h | d (5m)")),
    };
    Ok(n * m)
}

// ── calendars ──────────────────────────────────────────────────────────

/// A string or a list of them.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum OneOrMany {
    One(String),
    Many(Vec<String>),
}

impl OneOrMany {
    fn list(&self) -> Vec<String> {
        match self {
            OneOrMany::One(s) => vec![s.clone()],
            OneOrMany::Many(v) => v.clone(),
        }
    }
}

/// Business hours: the days, the hours on them, the holidays, in a time
/// zone (daylight saving included).
///
/// ```toml
/// [calendar.office]
/// timezone = "Europe/Berlin"        # IANA name (default UTC)
/// days = ["mon-fri"]                # mon … sun, ranges allowed (default mon-fri)
/// hours = ["08:00-12:00", "13:00-18:00"]   # (default 08:00-18:00)
/// holidays = ["2026-12-24", "2026-12-25"]  # out of hours all day
/// ```
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Calendar {
    #[serde(default)]
    pub timezone: Option<String>,
    #[serde(default)]
    pub days: Vec<String>,
    #[serde(default)]
    pub hours: Option<OneOrMany>,
    #[serde(default)]
    pub holidays: Vec<String>,
}

const DAYS: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];

fn day_set(days: &[String]) -> Result<[bool; 7], String> {
    let mut set = [false; 7];
    let list: Vec<String> = if days.is_empty() { vec!["mon-fri".into()] } else { days.to_vec() };
    for d in &list {
        let d = d.trim().to_ascii_lowercase();
        let idx = |x: &str| DAYS.iter().position(|n| x.starts_with(n)).ok_or_else(|| format!("day `{x}`: mon | tue | wed | thu | fri | sat | sun (ranges: mon-fri)"));
        match d.split_once('-') {
            Some((a, b)) => {
                let (a, b) = (idx(a)?, idx(b)?);
                let mut i = a;
                loop {
                    set[i] = true;
                    if i == b {
                        break;
                    }
                    i = (i + 1) % 7;
                }
            }
            None => set[idx(&d)?] = true,
        }
    }
    Ok(set)
}

fn minutes(hm: &str) -> Result<u32, String> {
    let (h, m) = hm.trim().split_once(':').ok_or_else(|| format!("`{hm}`: HH:MM"))?;
    let (h, m): (u32, u32) = (h.parse().map_err(|_| format!("`{hm}`: HH:MM"))?, m.parse().map_err(|_| format!("`{hm}`: HH:MM"))?);
    if h > 24 || m > 59 || (h == 24 && m > 0) {
        return Err(format!("`{hm}`: HH:MM, 00:00 … 24:00"));
    }
    Ok(h * 60 + m)
}

fn spans(c: &Calendar) -> Result<Vec<(u32, u32)>, String> {
    let list = c.hours.as_ref().map(OneOrMany::list).unwrap_or_else(|| vec!["08:00-18:00".into()]);
    list.iter()
        .map(|r| {
            let (a, b) = r.split_once('-').ok_or_else(|| format!("hours `{r}`: HH:MM-HH:MM"))?;
            let (a, b) = (minutes(a)?, minutes(b)?);
            if a >= b {
                return Err(format!("hours `{r}`: the end comes after the start (split a night into two ranges)"));
            }
            Ok((a, b))
        })
        .collect()
}

impl Calendar {
    pub fn tz(&self) -> Result<chrono_tz::Tz, String> {
        let name = self.timezone.as_deref().unwrap_or("UTC");
        name.parse::<chrono_tz::Tz>().map_err(|_| format!("timezone `{name}`: an IANA name (Europe/Berlin, America/New_York, UTC)"))
    }

    pub fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        if let Err(e) = self.tz() {
            out.push(e);
        }
        if let Err(e) = day_set(&self.days) {
            out.push(e);
        }
        if let Err(e) = spans(self) {
            out.push(e);
        }
        for h in &self.holidays {
            if chrono::NaiveDate::parse_from_str(h, "%Y-%m-%d").is_err() {
                out.push(format!("holiday `{h}`: YYYY-MM-DD"));
            }
        }
        out
    }

    /// `08:00-12:00, 13:00-18:00`
    pub fn hours_text(&self) -> String {
        self.hours.as_ref().map(OneOrMany::list).unwrap_or_else(|| vec!["08:00-18:00".into()]).join(", ")
    }

    /// Is `at` in business hours?
    pub fn in_hours(&self, at: DateTime<Utc>) -> Result<bool, String> {
        let local = at.with_timezone(&self.tz()?);
        let date = local.date_naive().format("%Y-%m-%d").to_string();
        if self.holidays.iter().any(|h| h.trim() == date) {
            return Ok(false);
        }
        if !day_set(&self.days)?[local.weekday().num_days_from_monday() as usize] {
            return Ok(false);
        }
        let m = local.hour() * 60 + local.minute();
        Ok(spans(self)?.iter().any(|(a, b)| m >= *a && m < *b))
    }
}

// ── the family files ───────────────────────────────────────────────────

/// A family's `notify.toml`: routes only.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FamilyRoutes {
    #[serde(default)]
    pub route: Vec<Route>,
}

impl FamilyRoutes {
    /// Parse a family's file; channels and calendars there are refused by
    /// name (they are central).
    pub fn parse(text: &str, central: &str) -> Result<Self, String> {
        let v: toml::Table = toml::from_str(text).map_err(|e| e.to_string())?;
        for k in ["channel", "calendar"] {
            if v.contains_key(k) {
                return Err(format!("[{k}.…] belongs in the central file {central} — a family's file holds routes only"));
            }
        }
        toml::from_str(text).map_err(|e| e.to_string())
    }

    /// Read it; `Ok(None)` when there is none.
    pub fn read(path: &Path, central: &str) -> Result<Option<Self>, String> {
        match std::fs::read_to_string(path) {
            Ok(t) => Self::parse(&t, central).map(Some).map_err(|e| format!("{}: {e}", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }
}

/// What is wrong with a family's routes (`ao`: the defaults).
pub fn check_routes(routes: &[Route], family: &str, cfg: &Config) -> Vec<String> {
    route_problems(routes, family, cfg, crate::is_defaults(family))
}

/// What is wrong with a layer's routes.
pub(crate) fn route_problems(routes: &[Route], layer: &str, cfg: &Config, is_ao: bool) -> Vec<String> {
    let mut out = Vec::new();
    let mut names: BTreeMap<&str, usize> = BTreeMap::new();
    for (i, r) in routes.iter().enumerate() {
        let at = format!("{layer} route {}", r.label(i));
        if let Some(n) = &r.name {
            *names.entry(n).or_default() += 1;
        }
        if r.off {
            if r.name.is_none() {
                out.push(format!("{at}: `off` needs the `name` of the route it switches off"));
            }
            if is_ao {
                out.push(format!("{at}: `off` is for a family's file — in ao's, delete the route"));
            }
            continue;
        }
        if !r.to.is_empty() && !r.channels_in(cfg).iter().any(|c| matches!(cfg.channel.get(c), Some(crate::Channel::Smtp(_)))) {
            out.push(format!("{at}: `to` mails people, so the route needs an smtp channel"));
        }
        if r.forced && !is_ao {
            out.push(format!("{at}: `forced` is family ao's only"));
        }
        if r.events.is_empty() {
            out.push(format!("{at}: names no events"));
        }
        if r.channels.is_empty() && r.channel_kinds.is_empty() && r.escalation.is_none() {
            out.push(format!("{at}: names no channels"));
        }
        for ch in &r.fallback {
            if !cfg.channel.contains_key(ch) {
                out.push(format!("{at}: fallback: no channel `{ch}`"));
            }
        }
        if let Some(e) = &r.escalation {
            if !cfg.escalation.contains_key(e) {
                out.push(format!("{at}: no escalation policy `{e}` ([escalation.{e}] in the central file)"));
            }
        }
        for k in &r.channel_kinds {
            if !CHANNEL_KINDS.contains(&k.as_str()) {
                out.push(format!("{at}: channel kind `{k}`: {}", CHANNEL_KINDS.join(" | ")));
            }
        }
        for ch in &r.channels {
            if !cfg.channel.contains_key(ch) {
                out.push(format!("{at}: no channel `{ch}`{}", cfg.path.as_ref().map(|p| format!(" in {}", p.display())).unwrap_or_default()));
            }
        }
        if r.when != When::Always {
            let c = r.calendar.as_deref().unwrap_or(DEFAULT_CALENDAR);
            if !cfg.calendar.contains_key(c) {
                out.push(format!("{at}: when = \"{}\" needs a calendar `{c}` ([calendar.{c}] in the central file)", r.when.word()));
            }
        } else if let Some(c) = &r.calendar {
            if !cfg.calendar.contains_key(c) {
                out.push(format!("{at}: no calendar `{c}`"));
            }
        }
        if let Err(e) = r.throttle_secs() {
            out.push(format!("{at}: {e}"));
        }
        if let Err(e) = r.mail_secs() {
            out.push(format!("{at}: {e}"));
        }
        if let Some(p) = r.runbook.as_deref().and_then(runbook_problem) {
            out.push(format!("{at}: {p}"));
        }
        if let Some(t) = &r.template {
            if !cfg.template.contains_key(t) {
                out.push(format!("{at}: no template `{t}` ([template.{t}] in the central file)"));
            }
        }
        if r.digest.is_some() && !r.group_by.is_empty() {
            out.push(format!("{at}: `digest` or `group_by`, not both"));
        }
        if r.group_wait.is_some() && r.group_by.is_empty() {
            out.push(format!("{at}: `group_wait` needs `group_by`"));
        }
        if let Err(e) = crate::digest::window_secs(r) {
            out.push(format!("{at}: {e}"));
        }
        if crate::digest::gathers(r) && r.escalation.is_some() {
            out.push(format!("{at}: a gathering route (`digest`, `group_by`) cannot escalate"));
        }
    }
    for (n, c) in names {
        if c > 1 {
            out.push(format!("{layer}: {c} routes are named `{n}`"));
        }
    }
    out
}

// ── the effective routes ───────────────────────────────────────────────

/// One layer of routes.
#[derive(Debug, Clone)]
pub struct Layer {
    /// the family whose routes they are (`ao` for the defaults)
    pub family: String,
    /// `ao` | `product` | `family`
    pub role: &'static str,
    pub path: Option<PathBuf>,
    pub routes: Vec<Route>,
}

/// How a route stands in the effective set.
#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    /// a route of the family's own layer
    Own,
    /// a lower layer's, in force
    Inherited,
    /// family ao's forced route
    Forced,
    /// a higher layer's route of the same name replaces it
    Replaced { by: String },
    /// a higher layer switched it off
    Off { by: String },
}

impl Status {
    pub fn word(&self) -> String {
        match self {
            Status::Own => "own".into(),
            Status::Inherited => "inherited".into(),
            Status::Forced => "forced".into(),
            Status::Replaced { by } => format!("replaced by {by}"),
            Status::Off { by } => format!("off in {by}"),
        }
    }
    pub fn active(&self) -> bool {
        matches!(self, Status::Own | Status::Inherited | Status::Forced)
    }
}

#[derive(Debug, Clone)]
pub struct EffectiveRoute {
    /// the layer's place: 0 ao, 1 product, 2 family
    pub rank: usize,
    pub family: String,
    pub path: Option<PathBuf>,
    pub index: usize,
    pub route: Route,
    pub status: Status,
}

impl EffectiveRoute {
    pub fn label(&self) -> String {
        format!("{}:{}", self.family, self.route.label(self.index))
    }
}

/// The routes in force for one family (and the product its event is for).
#[derive(Debug, Clone)]
pub struct Effective<'c> {
    pub cfg: &'c Config,
    pub layers: Vec<Layer>,
    /// a family file that could not be read (its layer is left out)
    pub problems: Vec<String>,
    /// the state file (throttles, open alerts)
    pub state_path: PathBuf,
    /// this route alone, judged by the time it is now ([`crate::later`])
    pub only: Option<String>,
}

/// What one route did with one event.
#[derive(Debug, Clone, PartialEq)]
pub struct Decision {
    pub route: String,
    pub file: Option<PathBuf>,
    /// `sent` | `outside its window (…)` | `throttled (… s to go)` | `shadowed by <family>`
    pub verdict: String,
    pub channels: Vec<String>,
    /// where a failed delivery of this route goes instead
    pub fallback: Vec<String>,
    /// the route's escalation policy, the person on duty its level 0 (or the
    /// resolution's) reaches, and the channels of `channels` that are the
    /// escalation's
    pub escalation: Option<String>,
    pub person: Option<String>,
    pub escalated: Vec<String>,
    /// a trigger that begins the escalation, though its level 0 may reach
    /// nobody: `Some(true)` = nobody is to be told at once (quiet hours,
    /// delayed rules), the level is not told again
    pub begins: Option<bool>,
    /// a silence, a window, an inhibition or the route's hours hold it back
    pub held: bool,
    /// what the decision took in the state for its message: given back when
    /// nothing of it arrives
    pub taken: Vec<Taken>,
}

/// What a decision took in the state, and what stood there before.
#[derive(Debug, Clone, PartialEq)]
pub enum Taken {
    /// the throttle's window (`State::sent`)
    Throttle { key: String, before: Option<i64> },
    /// the cause's mail of its window (`State::mailed`), sent to these
    Mail { key: String, before: Option<crate::digest::Mailed>, to: Vec<String> },
}

/// The outcome of a dispatch.
#[derive(Debug, Clone, Default)]
pub struct Dispatch {
    pub decisions: Vec<Decision>,
    pub deliveries: Vec<Delivery>,
    pub problems: Vec<String>,
    /// a fallback channel → the failed channel it stood in for
    pub fallback_for: BTreeMap<String, String>,
    /// the message's id was sent everywhere before: nothing done now
    pub already: bool,
    /// the persons' targets without an address
    pub nobody: Vec<String>,
}

/// Between a channel and the account its mail goes to.
const TO: &str = " to ";

fn person_target(channel: &str, account: &str) -> String {
    format!("{channel}{TO}{account}")
}

impl<'c> Effective<'c> {
    /// Family ao's routes, the product's (when another family) and the
    /// family's own. A family file that cannot be read is a PROBLEM and its
    /// layer is left out — the defaults still deliver.
    pub fn load(cfg: &'c Config, family: &str, product: Option<&str>) -> Result<Self, String> {
        let central = cfg.path.clone().unwrap_or_else(crate::config_path);
        let mut e = Effective { cfg, layers: vec![Layer { family: "ao".into(), role: "ao", path: cfg.path.clone(), routes: defaults_layer(&cfg.route) }], problems: Vec::new(), state_path: state::path(), only: None };
        let add = |fam: &str, role: &'static str, e: &mut Effective| {
            let p = family_routes_path(&central, fam);
            match FamilyRoutes::read(&p, &central.display().to_string()) {
                Ok(Some(f)) => {
                    let probs = route_problems(&f.route, fam, cfg, false);
                    if probs.is_empty() {
                        e.layers.push(Layer { family: fam.into(), role, path: Some(p), routes: f.route });
                    } else {
                        e.problems.push(format!("{}: {}", p.display(), probs.join("; ")));
                    }
                }
                Ok(None) => e.layers.push(Layer { family: fam.into(), role, path: None, routes: Vec::new() }),
                Err(err) => e.problems.push(err),
            }
        };
        if let Some(p) = product.filter(|p| !p.is_empty() && *p != family && !crate::is_defaults(p)) {
            add(p, "product", &mut e);
        }
        if !crate::is_defaults(family) && !family.is_empty() {
            add(family, "family", &mut e);
        }
        Ok(e)
    }

    /// An `Effective` over the given layers (tests, a candidate file).
    pub fn with_layers(cfg: &'c Config, layers: Vec<Layer>, state_path: PathBuf) -> Self {
        Effective { cfg, layers, problems: Vec::new(), state_path, only: None }
    }

    /// Every route of every layer, with how it stands.
    pub fn routes(&self) -> Vec<EffectiveRoute> {
        let top = self.layers.len().saturating_sub(1);
        let mut out = Vec::new();
        for (rank, l) in self.layers.iter().enumerate() {
            for (i, r) in l.routes.iter().enumerate() {
                if r.off {
                    continue;
                }
                let above = r.name.as_ref().and_then(|n| self.layers[rank + 1..].iter().rev().find_map(|h| h.routes.iter().find(|x| x.name.as_ref() == Some(n)).map(|x| (h.family.clone(), x.off))));
                let status = if r.forced && rank == 0 {
                    Status::Forced
                } else {
                    match above {
                        Some((by, true)) => Status::Off { by },
                        Some((by, false)) => Status::Replaced { by },
                        None if rank == top && rank > 0 => Status::Own,
                        None if rank == top && self.layers.len() == 1 => Status::Own,
                        None => Status::Inherited,
                    }
                };
                out.push(EffectiveRoute { rank, family: l.family.clone(), path: l.path.clone(), index: i, route: r.clone(), status });
            }
        }
        out
    }

    /// Which routes take `ev`, and why the others do not (no deliveries).
    pub fn decide(&self, ev: &Event, now: DateTime<Utc>, st: &mut State, apply_throttle: bool) -> Vec<Decision> {
        let routes = self.routes();
        // a message with an id is judged by when it happened: one that had to
        // wait for the notifier still reaches the route of its hour
        let happened = ev.id.as_ref().filter(|_| self.only.is_none()).and_then(|_| DateTime::parse_from_rfc3339(&ev.at).ok()).map_or(now, |t| t.with_timezone(&Utc));
        let matching: Vec<&EffectiveRoute> = routes.iter().filter(|r| r.status.active() && r.route.matches(ev)).collect();
        let only = |r: &&&EffectiveRoute| self.only.as_ref().is_none_or(|o| *o == r.label());
        let top = matching.iter().filter(|r| r.status != Status::Forced).map(|r| r.rank).max();
        let resolve = ev.action == Action::Resolve;
        // SILENCES, MAINTENANCE WINDOWS, INHIBITION: before any route sends
        let held = crate::silence::held_back(self.cfg, st, ev, happened);
        let mut out = Vec::new();
        for r in matching.iter().filter(only) {
            let mut d = Decision { route: r.label(), file: r.path.clone(), verdict: "sent".into(), channels: r.route.channels_in(self.cfg), fallback: r.route.fallback.clone(), escalation: r.route.escalation.clone(), person: None, escalated: Vec::new(), begins: None, held: false, taken: Vec::new() };
            // THE ESCALATION'S TARGETS: level 0's person on duty now; a
            // resolution goes to every level its notice told
            if let Some(p) = &r.route.escalation {
                let targets = if resolve {
                    st.notices.get(&crate::rota::notice_key(p, &ev.dedup_key())).map(|n| (None, n.told_channels()))
                } else {
                    match self.cfg.escalation.get(p).and_then(|pol| pol.levels.first()).map(|l| crate::rota::targets(self.cfg, l, now, ev.severity)) {
                        Some(Ok(t)) => {
                            d.begins = Some(t.1.is_empty());
                            if t.1.is_empty() && d.channels.is_empty() {
                                d.verdict = "its level 0 tells nobody now, the next one follows".into();
                            }
                            Some(t)
                        }
                        Some(Err(e)) => {
                            // nobody at level 0 is no reason to tell nobody
                            // at the next
                            d.begins = Some(false);
                            d.verdict = format!("escalation {p}: {e}");
                            None
                        }
                        None => None,
                    }
                };
                if let Some((who, chans)) = targets {
                    d.person = who;
                    for c in chans {
                        if !d.channels.contains(&c) {
                            d.channels.push(c.clone());
                        }
                        d.escalated.push(c);
                    }
                }
            }
            if d.channels.is_empty() && d.escalation.is_some() && d.begins.is_none() {
                if d.verdict == "sent" {
                    d.verdict = "no notice to resolve".into();
                }
                out.push(d);
                continue;
            }
            if d.channels.is_empty() && d.begins.is_none() {
                d.verdict = format!("no channel of kind {}", r.route.channel_kinds.join(" | "));
                out.push(d);
                continue;
            }
            if r.status != Status::Forced && Some(r.rank) != top {
                d.verdict = format!("shadowed by {}", self.layers[top.unwrap_or(0)].family);
                d.nothing();
                out.push(d);
                continue;
            }
            if !resolve && r.route.when != When::Always {
                let name = r.route.calendar.as_deref().unwrap_or(DEFAULT_CALENDAR);
                let inside = self.cfg.calendar.get(name).ok_or_else(|| format!("no calendar `{name}`")).and_then(|c| c.in_hours(happened));
                let want = r.route.when == When::InHours;
                match inside {
                    Ok(i) if i != want => {
                        d.verdict = format!("outside its window ({} by calendar {name})", if i { "in hours" } else { "out of hours" });
                        d.nothing();
                        d.held = true;
                    }
                    Ok(_) => {}
                    Err(e) => {
                        d.verdict = format!("window: {e}");
                        d.nothing();
                    }
                }
            }
            if let Some(h) = held.as_ref().filter(|_| d.acts()) {
                d.verdict = h.clone();
                d.nothing();
                d.held = true;
            }
            if d.held && r.route.later && ev.action == Action::Trigger {
                st.keep_for_later(&d.route, ev, &d.verdict, now.timestamp());
                d.verdict.push_str(", told later if it is still open then");
            }
            self.address(&r.route, ev, &mut d);
            if !resolve && apply_throttle && d.acts() {
                if let Ok(Some(w)) = r.route.throttle_secs() {
                    let key = r.route.throttle_key_of(ev);
                    let before = st.sent.get(&format!("{}|{key}", r.label())).copied();
                    if let Err(left) = st.throttle(&r.label(), &key, w, now.timestamp()) {
                        d.verdict = format!("throttled ({left} s to go)");
                        d.nothing();
                    } else {
                        d.taken.push(Taken::Throttle { key: format!("{}|{key}", r.label()), before });
                    }
                }
            }
            if apply_throttle && r.route.holds_mail() {
                self.hold_mail(&r.route, &r.label(), ev, &mut d, st, now);
            }
            // A DIGEST, A GROUP: gathered now, sent by `deliver digests`
            if crate::digest::gathers(&r.route) && !d.channels.is_empty() {
                // a route that mails people gathers for each of them apart
                let (people, rest): (Vec<String>, Vec<String>) = std::mem::take(&mut d.channels).into_iter().partition(|c| self.person_of(c).is_some());
                if !rest.is_empty() {
                    d.verdict = crate::digest::gather(st, &r.label(), &r.route, &rest, ev, now);
                }
                for p in &people {
                    let said = crate::digest::gather(st, &format!("{}|{p}", r.label()), &r.route, std::slice::from_ref(p), ev, now);
                    if rest.is_empty() {
                        d.verdict = said;
                    }
                }
                d.taken.clear();
            }
            out.push(d);
        }
        out
    }

    /// A route with `mail_min_severity` or `mail_every`: the mail it does not
    /// send now leaves the decision, which says why.
    fn hold_mail(&self, r: &Route, label: &str, ev: &Event, d: &mut Decision, st: &mut State, now: DateTime<Utc>) {
        let is_mail = |c: &String| {
            let base = self.person_of(c).map_or_else(|| c.clone(), |(b, _)| b);
            !d.escalated.contains(c) && matches!(self.cfg.channel.get(&base), Some(crate::Channel::Smtp(_)))
        };
        let (mail, rest): (Vec<String>, Vec<String>) = d.channels.iter().cloned().partition(is_mail);
        if mail.is_empty() {
            return;
        }
        let key = format!("{label}|{}", ev.dedup_key());
        let before = st.mailed.get(&key).cloned();
        let why = match crate::digest::mail_now(st, label, r, &mail, ev, now) {
            Ok(()) => return d.taken.push(Taken::Mail { key, before, to: mail }),
            Err(why) => why,
        };
        d.verdict = if rest.is_empty() { why } else { format!("{}, {why}", d.verdict) };
        d.channels = rest;
    }

    /// A route with `to`: its smtp channels become one target per account
    /// (`mail to anna`).
    fn address(&self, r: &Route, ev: &Event, d: &mut Decision) {
        if r.to.is_empty() || d.channels.is_empty() {
            return;
        }
        let people = r.accounts_in(ev);
        let mut out = Vec::new();
        for c in std::mem::take(&mut d.channels) {
            if matches!(self.cfg.channel.get(&c), Some(crate::Channel::Smtp(_))) {
                out.extend(people.iter().map(|a| person_target(&c, a)));
            } else {
                out.push(c);
            }
        }
        if out.is_empty() {
            d.verdict = format!("nobody to mail (the event names no {})", r.to.join(", "));
        }
        d.channels = out;
    }

    /// The configuration with a channel for each person's target in `names`,
    /// its address from the account plane; what cannot be sent to leaves
    /// `names`: a person without an address for good (a problem, said), one
    /// the account plane could not be asked about as a failed delivery.
    pub(crate) fn with_people(&self, names: &mut Vec<String>, out: &mut Dispatch) -> (Config, BTreeMap<String, (String, String)>) {
        let mut cfg = self.cfg.clone();
        let mut addresses = BTreeMap::new();
        names.retain(|n| {
            let Some((base, account)) = self.person_of(n) else { return true };
            let Some(crate::Channel::Smtp(m)) = self.cfg.channel.get(&base) else { return true };
            let found = match self.cfg.address_of {
                Some(f) => f(&account),
                None => Ok(None),
            };
            match found {
                Ok(Some(a)) => {
                    let mut m = m.clone();
                    m.to = vec![a.clone()];
                    cfg.channel.insert(n.clone(), crate::Channel::Smtp(m));
                    addresses.insert(n.clone(), (account, a));
                    true
                }
                Ok(None) => {
                    out.problems.push(format!("{base}: the account {account} has no mail address, not told"));
                    out.nobody.push(n.clone());
                    false
                }
                Err(e) => {
                    out.deliveries.push(Delivery { channel: n.clone(), kind: "smtp".into(), ok: false, detail: format!("the address of the account {account}: {e}") });
                    false
                }
            }
        });
        (cfg, addresses)
    }

    /// The smtp channel and the account of a person's target.
    fn person_of(&self, name: &str) -> Option<(String, String)> {
        if self.cfg.channel.contains_key(name) {
            return None;
        }
        name.split_once(TO).map(|(c, a)| (c.to_string(), a.to_string()))
    }

    /// THE DRY RUN of a dispatch (`ntfr send --dry-run`): which routes
    /// would take `ev` now and the channels they would send it to — the
    /// throttles judged against a copy of the state; nothing sent, nothing
    /// stored.
    pub fn preview(&self, ev: &Event, now: DateTime<Utc>) -> Vec<Decision> {
        let mut st = State::read(&self.state_path);
        self.decide(ev, now, &mut st, true)
    }

    /// Deliver `ev` where the effective routes say, now.
    pub fn dispatch(&self, ev: &Event) -> Dispatch {
        self.dispatch_at(ev, Utc::now(), true)
    }

    /// [`Effective::dispatch`] at `now`; `apply_throttle = false` for a test.
    pub fn dispatch_at(&self, ev: &Event, now: DateTime<Utc>, apply_throttle: bool) -> Dispatch {
        let mut out = Dispatch { problems: self.problems.clone(), ..Default::default() };
        let routes = self.routes();
        let acked = ev.kind.rsplit('.').next() == Some("acknowledged");
        let needs_state = acked
            || ev.id.is_some()
            || !self.cfg.inhibit.is_empty()
            || !self.cfg.escalation.is_empty()
            || routes.iter().any(|r| r.route.holds_mail() && r.route.matches(ev))
            || routes.iter().any(|r| r.route.later || r.route.throttle.is_some() || r.route.escalation.is_some() || crate::digest::gathers(&r.route))
            || self.cfg.channel.values().any(|c| c.stateful());
        // one program at a time for a cause: a second one with the same
        // message waits and sees what the first one sent
        let _turn = needs_state.then(|| state::turn(&self.state_path, &ev.dedup_key()));
        // phase 1, under the lock: the decisions (and the throttles they
        // take), the notices they open or resolve, an acknowledgement
        let (decisions, snapshot) = if needs_state {
            let ((d, s), p) = state::with(&self.state_path, now.timestamp(), |st| {
                // a message tried before: only where it is still missing, past
                // the window and the throttle it has passed already
                if let Some(left) = ev.id.as_ref().and_then(|i| st.messages.get(i)).map(|m| m.left.clone()) {
                    return (left.iter().map(|l| l.decision()).collect(), st.clone());
                }
                let d = self.decide(ev, now, st, apply_throttle);
                if let Some(i) = ev.id.as_ref().filter(|_| d.iter().any(|x| !x.channels.is_empty())) {
                    let left = d.iter().filter(|x| !x.channels.is_empty()).map(state::Left::of).collect();
                    st.messages.insert(i.clone(), state::Told { at: now.timestamp(), left });
                    st.dirty = true;
                }
                notices_of(ev, &d, st, now);
                if acked || ev.action == Action::Resolve {
                    st.forget_later(&ev.dedup_key());
                }
                // the open alerts inhibition reads
                if !self.cfg.inhibit.is_empty() {
                    crate::silence::track(st, ev, now.timestamp());
                }
                if acked {
                    st.acknowledge(&ev.dedup_key(), ev.fields.get("by").map(String::as_str).unwrap_or("?"), "event", ev.fields.get("comment").map(String::as_str).unwrap_or(""), now.timestamp());
                }
                (d, st.clone())
            });
            out.problems.extend(p);
            (d, s)
        } else {
            let mut st = State::default();
            (self.decide(ev, now, &mut st, apply_throttle), st)
        };
        let mut names: Vec<String> = Vec::new();
        for d in &decisions {
            for c in &d.channels {
                if !names.contains(c) {
                    names.push(c.clone());
                }
            }
        }
        out.decisions = decisions;
        if names.is_empty() {
            out.already = ev.id.as_ref().is_some_and(|i| snapshot.messages.contains_key(i));
            return out;
        }
        let mut direct = names.clone();
        let (cfg, addresses) = self.with_people(&mut direct, &mut out);
        // the deliveries, outside the lock
        let mut local = snapshot.clone();
        local.dirty = false;
        // the template each channel's route names (the first route naming it)
        let mut by: BTreeMap<String, String> = BTreeMap::new();
        for er in routes.iter().filter(|r| r.route.template.is_some()) {
            if let Some(d) = out.decisions.iter().find(|d| d.route == er.label()) {
                for c in &d.channels {
                    by.entry(c.clone()).or_insert_with(|| er.route.template.clone().unwrap_or_default());
                }
            }
        }
        // THE ACKNOWLEDGE LINK: a trigger that opened a notice carries it
        let opened = out.decisions.iter().any(|d| !d.escalated.is_empty() && d.channels.iter().any(|c| d.escalated.contains(c)));
        let stamped = if opened { crate::acklink::stamp(self.cfg, ev, out.decisions.iter().find_map(|d| d.person.as_deref()), now.timestamp()) } else { ev.clone() };
        // THE RUNBOOK LINK: the first route that sends and names one; an
        // event that brings its own `runbook` keeps it
        let stamped = match routes.iter().filter(|r| r.route.runbook.is_some()).find(|er| out.decisions.iter().any(|d| d.route == er.label() && !d.channels.is_empty())) {
            Some(er) if !stamped.fields.contains_key("runbook") => {
                let link = runbook_link(er.route.runbook.as_deref().unwrap_or_default().trim(), &stamped);
                stamped.field("runbook", &link)
            }
            _ => stamped,
        };
        let ev = &stamped;
        out.deliveries.extend(cfg.deliver_by(ev, &direct, &mut local, &by));
        // what a mail server says may name the address: the account instead
        for d in &mut out.deliveries {
            if let Some((account, a)) = addresses.get(&d.channel) {
                d.detail = hide(&d.detail, a, account);
            }
        }
        // THE FALLBACK: a route whose delivery failed sends to its fallback
        // channels, each once
        let failed: Vec<String> = out.deliveries.iter().filter(|d| !d.ok).map(|d| d.channel.clone()).collect();
        let mut fb: Vec<String> = Vec::new();
        for d in &out.decisions {
            if let Some(f) = d.channels.iter().find(|c| failed.contains(c)) {
                for c in &d.fallback {
                    if !names.contains(c) && !fb.contains(c) {
                        fb.push(c.clone());
                        out.fallback_for.insert(c.clone(), f.clone());
                    }
                }
            }
        }
        if !fb.is_empty() {
            out.deliveries.extend(self.cfg.deliver_with(ev, &fb, &mut local));
        }
        // phase 2: what the stateful destinations opened or closed, the
        // channels' failure rows
        let mut deliveries = out.deliveries.clone();
        for d in &mut deliveries {
            if let Some((base, _)) = self.person_of(&d.channel) {
                d.channel = base;
            }
        }
        // where the message has arrived: the far end took it, a fallback stood
        // in for it, or the person has no address
        let arrived: Vec<String> = {
            let ok: Vec<&str> = out.deliveries.iter().filter(|d| d.ok).map(|d| d.channel.as_str()).collect();
            let stood_in = out.fallback_for.iter().filter(|(c, _)| ok.contains(&c.as_str())).map(|(_, f)| f.clone());
            ok.iter().map(|c| c.to_string()).chain(stood_in).chain(out.nobody.iter().cloned()).collect()
        };
        let (_, p) = state::with(&self.state_path, now.timestamp(), |st| {
            if needs_state {
                st.bring(&snapshot, &local);
            }
            st.account(&deliveries, now.timestamp());
            for d in &out.decisions {
                // level 0 has reached somebody
                if d.escalated.iter().any(|c| arrived.contains(c)) && ev.action == Action::Trigger {
                    let key = d.escalation.as_ref().map(|p| crate::rota::notice_key(p, &ev.dedup_key())).unwrap_or_default();
                    if let Some(t) = st.notices.get_mut(&key).filter(|n| n.open()).and_then(|n| n.told.get_mut(&0)).filter(|t| t.unreached) {
                        t.unreached = false;
                        st.dirty = true;
                    }
                }
                // nothing arrived: the next report of the cause is not held
                // back. (A message with an id is brought again by its sender.)
                if ev.id.is_none() {
                    give_back(st, d, &arrived, now.timestamp());
                }
            }
            if let Some(m) = ev.id.as_ref().and_then(|i| st.messages.get_mut(i)) {
                for l in &mut m.left {
                    l.channels.retain(|c| !arrived.contains(c));
                }
                m.left.retain(|l| !l.channels.is_empty());
                st.dirty = true;
            }
        });
        out.problems.extend(p);
        // THE DELIVERY LOG
        let recs = log_records(ev, &out.decisions, &out.deliveries, &out.fallback_for, now);
        if let Err(e) = crate::log::append(&crate::log::dir_of(&self.state_path), &recs) {
            out.problems.push(format!("delivery log: {e}"));
        }
        out
    }
}

/// What a decision of which nothing arrived had taken: back as it was.
fn give_back(st: &mut State, d: &Decision, arrived: &[String], now: i64) {
    let none = |to: &[String]| !to.iter().any(|c| arrived.contains(c));
    for t in &d.taken {
        match t {
            Taken::Throttle { key, before } if none(&d.channels) && st.sent.get(key) == Some(&now) => {
                match before {
                    Some(b) => st.sent.insert(key.clone(), *b),
                    None => st.sent.remove(key),
                };
                st.dirty = true;
            }
            Taken::Mail { key, before, to } if none(to) && st.mailed.get(key).is_some_and(|m| m.at == now) => {
                match before {
                    Some(b) => st.mailed.insert(key.clone(), b.clone()),
                    None => st.mailed.remove(key),
                };
                st.dirty = true;
            }
            _ => {}
        }
    }
}

impl Decision {
    /// Does it send, or begin an escalation?
    fn acts(&self) -> bool {
        !self.channels.is_empty() || self.begins.is_some()
    }
    /// It does neither.
    fn nothing(&mut self) {
        self.channels.clear();
        self.begins = None;
    }
}

/// `text` without the address `a` (any case): the account instead.
pub(crate) fn hide(text: &str, a: &str, account: &str) -> String {
    let (low, a) = (text.to_ascii_lowercase(), a.to_ascii_lowercase());
    let mut out = String::new();
    let mut at = 0;
    while let Some(i) = low[at..].find(&a).filter(|_| !a.is_empty()) {
        out.push_str(&text[at..at + i]);
        out.push_str(&format!("account {account}"));
        at += i + a.len();
    }
    out.push_str(&text[at..]);
    out
}

/// The notices a dispatch opens (a trigger that begins an escalation; its
/// level 0 has reached nobody until a delivery says so) or resolves: every
/// notice of the cause, whatever its route is called by now.
fn notices_of(ev: &Event, ds: &[Decision], st: &mut State, now: DateTime<Utc>) {
    let dedup = ev.dedup_key();
    if ev.action == Action::Resolve {
        for n in st.notices.values_mut().filter(|n| n.dedup_key == dedup && n.open()) {
            n.resolved = Some(now.timestamp());
            st.dirty = true;
        }
        return;
    }
    for d in ds {
        let (Some(p), Some(quiet)) = (&d.escalation, d.begins) else { continue };
        let key = crate::rota::notice_key(p, &dedup);
        if st.notices.get(&key).is_none_or(|n| !n.open()) {
            let mut n = crate::rota::Notice { policy: p.clone(), dedup_key: dedup.clone(), route: d.route.clone(), event: ev.to_json(), labels: ev.labels.clone(), opened: now.timestamp(), ..Default::default() };
            n.told.insert(0, crate::rota::Told { at: now.timestamp(), person: d.person.clone(), channels: d.escalated.clone(), followups: Vec::new(), unreached: !quiet });
            st.notices.insert(key, n);
            st.dirty = true;
        }
    }
}

/// One log record per delivery: the route that took it (the first naming
/// the channel), the escalation it stands for, the channel a fallback
/// stood in for.
pub fn log_records(ev: &Event, ds: &[Decision], deliveries: &[Delivery], fallback_for: &BTreeMap<String, String>, now: DateTime<Utc>) -> Vec<crate::log::Record> {
    deliveries
        .iter()
        .map(|del| {
            let by = ds.iter().find(|d| d.channels.contains(&del.channel));
            let mut r = crate::log::Record::of(ev, del, by.map(|d| d.route.as_str()), now);
            if let Some(f) = fallback_for.get(&del.channel) {
                r.fallback_for = Some(f.clone());
                r.route = ds.iter().find(|d| d.fallback.contains(&del.channel) && d.channels.contains(f)).map(|d| d.route.clone());
            }
            if let Some(d) = by.filter(|d| d.escalated.contains(&del.channel)) {
                r.escalation = d.escalation.clone();
                r.level = Some(0);
                r.person = d.person.clone();
            }
            r
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn cfg() -> Config {
        cfg_at("http://127.0.0.1:1")
    }

    /// the same with its channels at `base`
    fn cfg_at(base: &str) -> Config {
        Config::parse(
            &r#"
[channel.mail]
kind = "webhook"
url = "http://127.0.0.1:1/mail"
[channel.pd]
kind = "webhook"
url = "http://127.0.0.1:1/pd"
[channel.chat]
kind = "webhook"
url = "http://127.0.0.1:1/chat"
[channel.audit]
kind = "webhook"
url = "http://127.0.0.1:1/audit"

[calendar.office]
timezone = "Europe/Berlin"
days = ["mon-fri"]
hours = ["08:00-12:00", "13:00-18:00"]
holidays = ["2026-12-25"]

[[route]]
name = "failures"
events = ["run.failed", "sla.breach"]
min_severity = "warning"
channels = ["mail"]

[[route]]
name = "chatter"
events = ["*"]
channels = ["chat"]

[[route]]
name = "audit"
events = ["access.refused", "legal-hold.*"]
channels = ["audit"]
forced = true
"#
            .replace("http://127.0.0.1:1", base),
        )
        .unwrap()
    }

    fn layer(family: &str, role: &'static str, text: &str) -> Layer {
        Layer { family: family.into(), role, path: Some(PathBuf::from(format!("/c/{family}/notify.toml"))), routes: FamilyRoutes::parse(text, "/c/ao/notify.toml").unwrap().route }
    }

    fn eff<'a>(c: &'a Config, more: Vec<Layer>) -> Effective<'a> {
        let mut layers = vec![Layer { family: "ao".into(), role: "ao", path: None, routes: c.route.clone() }];
        layers.extend(more);
        Effective::with_layers(c, layers, PathBuf::from("/nonexistent/state.json"))
    }

    fn sent(e: &Effective, ev: &Event, at: DateTime<Utc>) -> Vec<String> {
        let mut st = State::default();
        let mut v: Vec<String> = e.decide(ev, at, &mut st, true).into_iter().filter(|d| d.verdict.starts_with("sent")).flat_map(|d| d.channels).collect();
        v.dedup();
        v
    }

    /// A mail server on the loopback: it keeps whom each mail is for, and
    /// refuses the addresses holding `refused`, naming them as servers do.
    fn mail_server(refused: &'static str) -> (u16, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
        use std::io::{BufRead, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let got = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let keep = got.clone();
        std::thread::spawn(move || {
            for s in l.incoming().flatten() {
                let mut w = s.try_clone().unwrap();
                let mut lines = std::io::BufReader::new(s).lines().map_while(Result::ok);
                let _ = w.write_all(b"220 test\r\n");
                while let Some(c) = lines.next() {
                    let said = if let Some(a) = c.strip_prefix("RCPT TO:") {
                        if !refused.is_empty() && a.contains(refused) {
                            format!("550 no mailbox {}", a.to_uppercase())
                        } else {
                            keep.lock().unwrap().push(a.trim_matches(['<', '>']).to_string());
                            "250 ok".into()
                        }
                    } else if c == "DATA" {
                        let _ = w.write_all(b"354 go\r\n");
                        while lines.next().is_some_and(|x| x != ".") {}
                        "250 taken".into()
                    } else {
                        "250 ok".into()
                    };
                    let _ = w.write_all(format!("{said}\r\n").as_bytes());
                }
            }
        });
        (port, got)
    }

    fn people(account: &str) -> Result<Option<String>, String> {
        match account {
            "anna" | "bob" => Ok(Some(format!("{account}@example.org"))),
            "cut-off" => Err("the realm answered 503".into()),
            _ => Ok(None),
        }
    }

    fn desk_cfg(port: u16, more: &str) -> Config {
        let mut c = Config::parse(&format!(
            "[channel.mail]\nkind = \"smtp\"\nhost = \"127.0.0.1\"\nport = {port}\ntls = \"none\"\nfrom = \"desk@example.org\"\nto = [\"all@example.org\"]\n\n[[route]]\nname = \"people\"\nevents = [\"desk.*\", \"desk.opened\", \"desk.assigned\"]\nchannels = [\"mail\"]\nto = [\"requester\", \"assignee\"]\n{more}"
        ))
        .unwrap();
        c.address_of = Some(people);
        c
    }

    fn opened(requester: &str, assignee: &str) -> Event {
        let mut ev = Event::new("icsf", "incident.opened", crate::Severity::Info, "INC-1 printer").field("incident", "INC-1").field("requester", requester).field("assignee", assignee);
        ev.id = Some("m1".into());
        ev
    }

    // tests: send, routes
    #[test]
    fn a_route_mails_the_accounts_the_event_names_and_never_shows_an_address() {
        let (port, got) = mail_server("bob");
        let dir = tempfile::tempdir().unwrap();
        let c = desk_cfg(port, "");
        let mut e = eff(&c, vec![]);
        e.state_path = dir.path().join("state.json");
        // the same account twice is one mail; bob's server refuses him; carl has no address
        let d = e.dispatch_at(&opened("anna, carl", "Anna,bob"), Utc::now(), true);
        assert_eq!(*got.lock().unwrap(), ["anna@example.org"], "the person, not the channel's own list");
        assert_eq!(d.deliveries.iter().map(|x| (x.channel.as_str(), x.ok)).collect::<Vec<_>>(), [("mail to anna", true), ("mail to bob", false)]);
        assert!(d.problems.iter().any(|p| p.contains("the account carl has no mail address")), "{:?}", d.problems);
        // again under the same id: only bob
        let d = e.dispatch_at(&opened("anna, carl", "Anna,bob"), Utc::now(), true);
        assert_eq!(d.deliveries.iter().map(|x| x.channel.as_str()).collect::<Vec<_>>(), ["mail to bob"]);
        assert_eq!(got.lock().unwrap().len(), 1);
        // nothing kept or answered holds an address
        let mut kept = format!("{:?} {:?}", d.deliveries, d.problems);
        for f in std::fs::read_dir(dir.path()).unwrap().flatten() {
            let mut stack = vec![f.path()];
            while let Some(p) = stack.pop() {
                if p.is_dir() {
                    stack.extend(std::fs::read_dir(p).unwrap().flatten().map(|x| x.path()));
                } else {
                    kept.push_str(&std::fs::read_to_string(p).unwrap_or_default());
                }
            }
        }
        assert!(kept.contains("mail to bob"), "{kept}");
        assert!(!kept.to_lowercase().contains("@example.org"), "{kept}");
    }

    // tests: send
    #[test]
    fn a_message_is_sent_once_however_often_it_is_tried() {
        let (port, got) = mail_server("");
        let dir = tempfile::tempdir().unwrap();
        let c = desk_cfg(port, "throttle = \"1h\"\n");
        let mut e = eff(&c, vec![]);
        e.state_path = dir.path().join("state.json");
        // the account plane is away: the message is not lost
        let d = e.dispatch_at(&opened("cut-off", "anna"), Utc::now(), true);
        assert_eq!(d.deliveries.iter().filter(|x| !x.ok).count(), 1);
        for _ in 0..2 {
            let d = e.dispatch_at(&opened("cut-off", "anna"), Utc::now(), true);
            assert_eq!(d.deliveries.iter().map(|x| (x.channel.as_str(), x.ok)).collect::<Vec<_>>(), [("mail to cut-off", false)], "past the throttle, only the one missing");
        }
        assert_eq!(got.lock().unwrap().len(), 1);
        let mut all = opened("anna", "");
        all.id = Some("m2".into());
        all.kind = "incident.assigned".into();
        assert_eq!(e.dispatch_at(&all, Utc::now(), true).deliveries.len(), 1);
        let d = e.dispatch_at(&all, Utc::now(), true);
        assert!(d.already && d.deliveries.is_empty());
        assert_eq!(got.lock().unwrap().len(), 2);
        // nobody named: nothing sent, and said
        let mut none = opened("", "");
        none.id = None;
        let d = e.preview(&none, Utc::now());
        assert_eq!(d[0].verdict, "nobody to mail (the event names no requester, assignee)");
    }

    #[test]
    fn a_waiting_message_is_judged_by_the_hour_it_happened() {
        let c = desk_cfg(1, "when = \"in-hours\"\n[calendar.office]\ntimezone = \"Europe/Berlin\"\n");
        let e = eff(&c, vec![]);
        let mut ev = opened("anna", "");
        ev.at = monday_10().to_rfc3339();
        let night = monday_10() + chrono::Duration::hours(14);
        assert_eq!(e.preview(&ev, night)[0].verdict, "sent");
        ev.id = None;
        assert!(e.preview(&ev, night)[0].verdict.starts_with("outside its window"));
    }

    #[test]
    fn the_desks_standard_events_are_its_own_and_people_need_a_mail_channel() {
        assert!(event_matches("desk.opened", "icsf", "problem.raised") && event_matches("desk.approval-decided", "icsf", "request.approved"));
        assert!(event_matches("sla.breach", "icsf", "incident.breached"));
        assert!(!event_matches("desk.opened", "moni", "incident.opened"), "another family's incident is not the desk's");
        let e = Config::parse("[channel.chat]\nkind = \"webhook\"\nurl = \"http://x\"\n[[route]]\nevents = [\"desk.opened\"]\nchannels = [\"chat\"]\nto = [\"requester\"]\n").unwrap_err();
        assert!(e.contains("needs an smtp channel"), "{e}");
    }

    fn monday_10() -> DateTime<Utc> {
        // Monday 2026-11-02 10:00 Berlin = 09:00 UTC
        Utc.with_ymd_and_hms(2026, 11, 2, 9, 0, 0).unwrap()
    }

    #[test]
    fn the_shipped_migr_route_reaches_every_alertmanager_and_is_silent_without_one() {
        // no alertmanager channel: the route takes the event and sends it nowhere, no problem
        let none = Config::parse("[channel.mail]\nkind = \"webhook\"\nurl = \"http://127.0.0.1:1/m\"\n").unwrap();
        assert!(none.problems().is_empty());
        let layers = vec![Layer { family: "ao".into(), role: "ao", path: None, routes: defaults_layer(&none.route) }, layer("migr", "family", "")];
        let e = Effective::with_layers(&none, layers, PathBuf::from("/nonexistent/state.json"));
        let ev = Event::new("migr", "job.failed", Severity::Critical, "x");
        let mut st = State::default();
        let d = e.decide(&ev, monday_10(), &mut st, true);
        assert_eq!(d.len(), 1);
        assert_eq!((d[0].route.as_str(), d[0].verdict.as_str()), ("ao:migr-alertmanager", "no channel of kind alertmanager"));
        assert!(d[0].channels.is_empty());
        // two alertmanagers: both, by name; another family's event: not this route
        let two = Config::parse("[channel.am-b]\nkind = \"alertmanager\"\nurl = \"http://127.0.0.1:1\"\n[channel.am-a]\nkind = \"alertmanager\"\nurl = \"http://127.0.0.1:2\"\n[channel.mail]\nkind = \"webhook\"\nurl = \"http://127.0.0.1:1/m\"\n").unwrap();
        let layers = vec![Layer { family: "ao".into(), role: "ao", path: None, routes: defaults_layer(&two.route) }];
        let e = Effective::with_layers(&two, layers.clone(), PathBuf::from("/nonexistent/state.json"));
        assert_eq!(sent(&e, &ev, monday_10()), vec!["am-a", "am-b"]);
        assert!(sent(&e, &Event::new("wfen", "run.failed", Severity::Critical, "x"), monday_10()).is_empty());
        // a resolution goes the same way
        let done = Event::new("migr", "job.succeeded", Severity::Info, "x").action(Action::Resolve);
        assert_eq!(sent(&e, &done, monday_10()), vec!["am-a", "am-b"]);
        // the family switches it off by name; the central file replaces it by name
        let mut off = layers.clone();
        off.push(layer("migr", "family", "[[route]]\nname = \"migr-alertmanager\"\noff = true\n"));
        assert!(sent(&Effective::with_layers(&two, off, PathBuf::from("/x")), &ev, monday_10()).is_empty());
        let own = Config::parse("[channel.am]\nkind = \"alertmanager\"\nurl = \"http://127.0.0.1:1\"\n[channel.mail]\nkind = \"webhook\"\nurl = \"http://127.0.0.1:1/m\"\n[[route]]\nname = \"migr-alertmanager\"\nevents = [\"migr.job.*\"]\nchannels = [\"mail\"]\n").unwrap();
        let routes = defaults_layer(&own.route);
        let named: Vec<&Route> = routes.iter().filter(|r| r.name.as_deref() == Some("migr-alertmanager")).collect();
        assert_eq!(named.len(), 1, "the central file's route of that name replaces the shipped one");
        assert_eq!(named[0].channels, vec!["mail"]);
        assert!(routes.iter().any(|r| r.name.as_deref() == Some("hlth-alertmanager")), "the other shipped routes stay");
        // a kind no channel has is refused by name
        let e = Config::parse("[channel.m]\nkind = \"webhook\"\nurl = \"u\"\n[[route]]\nevents = [\"*\"]\nchannel_kinds = [\"pager\"]\n").unwrap_err();
        assert!(e.contains("channel kind `pager`"), "{e}");
    }

    #[test]
    fn the_shipped_hlth_route_takes_health_changes_and_their_recovery() {
        let two = Config::parse("[channel.am]\nkind = \"alertmanager\"\nurl = \"http://127.0.0.1:1\"\n[channel.mail]\nkind = \"webhook\"\nurl = \"http://127.0.0.1:1/m\"\n").unwrap();
        let layers = vec![Layer { family: "ao".into(), role: "ao", path: None, routes: defaults_layer(&two.route) }];
        let e = Effective::with_layers(&two, layers.clone(), PathBuf::from("/nonexistent/state.json"));
        let fail = Event::new("hlth", "ao.check.fail", Severity::Critical, "hlth: ao02 ceph:quorum is fail");
        assert_eq!(sent(&e, &fail, monday_10()), vec!["am"]);
        let back = Event::new("hlth", "ao.check.pass", Severity::Info, "x").action(Action::Resolve);
        assert_eq!(sent(&e, &back, monday_10()), vec!["am"]);
        let prov = Event::new("hlth", "provider.check.fail", Severity::Critical, "hlth: servicenow/prod provider:login is fail");
        assert_eq!(sent(&e, &prov, monday_10()), vec!["am"], "both scopes take the shipped route");
        assert_eq!(sent(&e, &back, monday_10()), vec!["am"]);
        // only hlth's events: migr's go their own route, wfen's none of them
        assert!(sent(&e, &Event::new("wfen", "run.failed", Severity::Critical, "x"), monday_10()).is_empty());
        // the family switches it off by name
        let mut off = layers;
        off.push(layer("hlth", "family", "[[route]]\nname = \"hlth-alertmanager\"\noff = true\n"));
        assert!(sent(&Effective::with_layers(&two, off, PathBuf::from("/x")), &fail, monday_10()).is_empty());
        // no alertmanager channel: nowhere, no problem
        let none = Config::parse("[channel.mail]\nkind = \"webhook\"\nurl = \"http://127.0.0.1:1/m\"\n").unwrap();
        let layers = vec![Layer { family: "ao".into(), role: "ao", path: None, routes: defaults_layer(&none.route) }];
        assert!(sent(&Effective::with_layers(&none, layers, PathBuf::from("/x")), &fail, monday_10()).is_empty());
    }

    #[test]
    fn the_shipped_moni_route_reaches_every_servicenow_and_only_moni_problems() {
        let none = Config::parse("[channel.mail]\nkind = \"webhook\"\nurl = \"http://127.0.0.1:1/m\"\n").unwrap();
        let layers = vec![Layer { family: "ao".into(), role: "ao", path: None, routes: defaults_layer(&none.route) }, layer("moni", "family", "")];
        let e = Effective::with_layers(&none, layers, PathBuf::from("/nonexistent/state.json"));
        let ev = Event::new("moni", "problem.opened", Severity::Critical, "x").field("trigger", "t").field("asset", "a");
        let mut st = State::default();
        let d = e.decide(&ev, monday_10(), &mut st, true);
        assert_eq!((d[0].route.as_str(), d[0].verdict.as_str()), ("ao:moni-servicenow", "no channel of kind servicenow"), "no channel: no write");
        let sn = Config::parse("[channel.snow]\nkind = \"servicenow\"\ninstance = \"acme.service-now.com\"\nusername = \"u\"\npassword = \"env:P\"\n").unwrap();
        let layers = vec![Layer { family: "ao".into(), role: "ao", path: None, routes: defaults_layer(&sn.route) }];
        let e = Effective::with_layers(&sn, layers.clone(), PathBuf::from("/nonexistent/state.json"));
        assert_eq!(sent(&e, &ev, monday_10()), vec!["snow"]);
        let ack = Event::new("moni", "problem.acknowledged", Severity::Critical, "x").field("by", "alice");
        assert_eq!(sent(&e, &ack, monday_10()), vec!["snow"]);
        assert_eq!(sent(&e, &Event::new("moni", "problem.resolved", Severity::Info, "x"), monday_10()), vec!["snow"]);
        assert!(sent(&e, &Event::new("moni", "standing.stopped", Severity::Critical, "x"), monday_10()).is_empty());
        assert!(sent(&e, &Event::new("migr", "job.failed", Severity::Critical, "x"), monday_10()).is_empty());
        let mut off = layers;
        off.push(layer("moni", "family", "[[route]]\nname = \"moni-servicenow\"\noff = true\n"));
        assert!(sent(&Effective::with_layers(&sn, off, PathBuf::from("/x")), &ev, monday_10()).is_empty());
    }

    #[test]
    fn hlths_two_scopes_go_their_own_ways() {
        // the family file switches the shipped route off and sends AO health
        // to the platform's on-call, provider health to the estate's operations
        let c = Config::parse("[channel.oncall]\nkind = \"alertmanager\"\nurl = \"http://127.0.0.1:1\"\n[channel.ops]\nkind = \"webhook\"\nurl = \"http://127.0.0.1:1/ops\"\n").unwrap();
        let mut layers = vec![Layer { family: "ao".into(), role: "ao", path: None, routes: defaults_layer(&c.route) }];
        layers.push(layer("hlth", "family", "[[route]]\nname = \"hlth-alertmanager\"\noff = true\n[[route]]\nname = \"platform-oncall\"\nevents = [\"hlth.ao.*\"]\nchannels = [\"oncall\"]\n[[route]]\nname = \"estate-operations\"\nevents = [\"hlth.provider.*\"]\nchannels = [\"ops\"]\n"));
        let e = Effective::with_layers(&c, layers, PathBuf::from("/x"));
        assert_eq!(sent(&e, &Event::new("hlth", "ao.check.fail", Severity::Critical, "x"), monday_10()), vec!["oncall"]);
        assert_eq!(sent(&e, &Event::new("hlth", "provider.check.fail", Severity::Critical, "x"), monday_10()), vec!["ops"]);
        assert_eq!(sent(&e, &Event::new("hlth", "provider.check.pass", Severity::Info, "x").action(Action::Resolve), monday_10()), vec!["ops"], "the recovery goes where the alert went");
        // negative: neither scope's route takes the other's events
        assert!(!event_matches("hlth.ao.*", "hlth", "provider.check.fail"));
        assert!(!event_matches("hlth.provider.*", "hlth", "ao.check.warn"));
    }

    #[test]
    fn globs_and_standard_events() {
        assert!(glob("nightly-*", "nightly-eu"));
        assert!(glob("a?c*", "abcdef"));
        assert!(!glob("nightly-*", "daily"));
        assert!(event_matches("run.failed", "wfen", "run.failed"));
        assert!(event_matches("wfen.run.*", "wfen", "run.held"));
        assert!(!event_matches("prot.*", "wfen", "run.failed"));
        assert!(event_matches("sla.breach", "wfen", "sla.missed"));
        assert!(event_matches("wfen.sla.warning", "wfen", "sla.at-risk"));
        assert!(!event_matches("sla.warning", "wfen", "sla.breached"));
        assert!(pattern_matches("wfen.sla.*", "wfen.sla.breached"));
    }

    #[test]
    fn the_defaults_reach_every_family() {
        let c = cfg();
        let e = eff(&c, vec![layer("prot", "family", "")]);
        let ev = Event::new("prot", "run.failed", Severity::Error, "x");
        assert_eq!(sent(&e, &ev, monday_10()), vec!["mail", "chat"]);
        assert!(e.routes().iter().all(|r| r.status != Status::Own));
    }

    #[test]
    fn a_family_route_replaces_switches_off_and_shadows() {
        let c = cfg();
        let wfen = layer(
            "wfen",
            "family",
            r#"
[[route]]
name = "failures"
events = ["run.failed"]
runs = ["nightly-*"]
channels = ["pd"]

[[route]]
name = "chatter"
off = true

[[route]]
name = "no-audit"
events = ["access.refused"]
channels = ["chat"]
"#,
        );
        let e = eff(&c, vec![wfen]);
        let st: BTreeMap<String, String> = e.routes().into_iter().map(|r| (r.label(), r.status.word())).collect();
        assert_eq!(st["ao:failures"], "replaced by wfen");
        assert_eq!(st["ao:chatter"], "off in wfen");
        assert_eq!(st["ao:audit"], "forced");
        assert_eq!(st["wfen:failures"], "own");
        let nightly = Event::new("wfen", "run.failed", Severity::Error, "x").field("run", "nightly-eu");
        assert_eq!(sent(&e, &nightly, monday_10()), vec!["pd"]);
        // another run: wfen's route does not match, ao's `failures` is replaced → nobody
        let other = Event::new("wfen", "run.failed", Severity::Error, "x").field("run", "adhoc-1");
        assert!(sent(&e, &other, monday_10()).is_empty());
        // forced: the audit route applies beside the family's own
        let refused = Event::new("wfen", "access.refused", Severity::Warning, "x");
        assert_eq!(sent(&e, &refused, monday_10()), vec!["audit", "chat"]);
        // shadowing: wfen's route for an event makes ao's for it silent
        let mut stt = State::default();
        let d = e.decide(&refused, monday_10(), &mut stt, true);
        assert!(d.iter().all(|d| !d.verdict.starts_with("shadowed")));
    }

    #[test]
    fn the_most_specific_layer_decides_and_the_product_sits_between() {
        let c = cfg();
        let prot = layer("prot", "product", "[[route]]\nname = \"prot-failures\"\nevents = [\"run.failed\"]\ncards = [\"backup-*\"]\nchannels = [\"pd\"]\n");
        let e = eff(&c, vec![prot, layer("wfen", "family", "")]);
        let ev = Event::new("wfen", "run.failed", Severity::Error, "x").field("card", "backup-db").field("family", "prot");
        let mut st = State::default();
        let d = e.decide(&ev, monday_10(), &mut st, true);
        let v: Vec<(String, String)> = d.iter().map(|d| (d.route.clone(), d.verdict.clone())).collect();
        assert!(v.contains(&("ao:failures".into(), "shadowed by prot".into())), "{v:?}");
        assert!(v.contains(&("prot:prot-failures".into(), "sent".into())), "{v:?}");
    }

    #[test]
    fn time_windows_follow_the_calendar_with_its_time_zone() {
        let c = cfg();
        let wfen = layer("wfen", "family", "[[route]]\nname = \"night\"\nevents = [\"run.failed\"]\nwhen = \"out-of-hours\"\nchannels = [\"pd\"]\n[[route]]\nname = \"day\"\nevents = [\"run.failed\"]\nwhen = \"in-hours\"\nchannels = [\"mail\"]\n");
        let e = eff(&c, vec![wfen]);
        let ev = Event::new("wfen", "run.failed", Severity::Error, "x");
        assert_eq!(sent(&e, &ev, monday_10()), vec!["mail"]);
        // 12:30 Berlin: the lunch gap
        assert_eq!(sent(&e, &ev, Utc.with_ymd_and_hms(2026, 11, 2, 11, 30, 0).unwrap()), vec!["pd"]);
        // Saturday, and the holiday
        assert_eq!(sent(&e, &ev, Utc.with_ymd_and_hms(2026, 10, 31, 9, 0, 0).unwrap()), vec!["pd"]);
        assert_eq!(sent(&e, &ev, Utc.with_ymd_and_hms(2026, 12, 25, 9, 0, 0).unwrap()), vec!["pd"]);
        // summer time: 07:30 UTC on 2026-07-01 is 09:30 in Berlin
        assert_eq!(sent(&e, &ev, Utc.with_ymd_and_hms(2026, 7, 1, 7, 30, 0).unwrap()), vec!["mail"]);
        // a resolution passes any window
        let done = Event::new("wfen", "run.failed", Severity::Error, "x").action(Action::Resolve);
        assert_eq!(sent(&e, &done, monday_10()), vec!["pd", "mail"]);
    }

    #[test]
    fn a_flapping_run_is_throttled_per_route_and_key() {
        let c = cfg();
        let wfen = layer("wfen", "family", "[[route]]\nname = \"failures\"\nevents = [\"run.failed\"]\nthrottle = \"5m\"\nchannels = [\"pd\"]\n");
        let e = eff(&c, vec![wfen]);
        let mut st = State::default();
        let r1 = Event::new("wfen", "run.failed", Severity::Error, "x").field("run", "r1");
        let t0 = monday_10();
        let v = |d: Vec<Decision>| d.into_iter().find(|d| d.route == "wfen:failures").unwrap().verdict;
        assert_eq!(v(e.decide(&r1, t0, &mut st, true)), "sent");
        assert_eq!(v(e.decide(&r1, t0 + chrono::Duration::seconds(60), &mut st, true)), "throttled (240 s to go)");
        let r2 = Event::new("wfen", "run.failed", Severity::Error, "x").field("run", "r2");
        assert_eq!(v(e.decide(&r2, t0 + chrono::Duration::seconds(60), &mut st, true)), "sent");
        assert_eq!(v(e.decide(&r1, t0 + chrono::Duration::seconds(301), &mut st, true)), "sent");
        assert_eq!(v(e.decide(&r1, t0 + chrono::Duration::seconds(302), &mut st, false)), "sent", "a test is not throttled");
    }

    #[test]
    fn family_files_are_checked() {
        let e = FamilyRoutes::parse("[channel.x]\nkind = \"webhook\"\nurl = \"u\"\n", "/c/ao/notify.toml").unwrap_err();
        assert!(e.contains("belongs in the central file /c/ao/notify.toml"), "{e}");
        let c = cfg();
        let f = FamilyRoutes::parse("[[route]]\nevents = [\"run.failed\"]\nchannels = [\"gone\"]\nforced = true\nwhen = \"in-hours\"\ncalendar = \"nope\"\nthrottle = \"5x\"\n[[route]]\noff = true\n", "c").unwrap();
        let p = route_problems(&f.route, "wfen", &c, false).join("; ");
        for want in ["no channel `gone`", "`forced` is family ao's only", "needs a calendar `nope`", "throttle `5x`", "`off` needs the `name`"] {
            assert!(p.contains(want), "{want}: {p}");
        }
        let bad = Config::parse("[calendar.office]\ntimezone = \"Mars/Olympus\"\ndays = [\"mon-xyz\"]\nhours = \"18:00-08:00\"\nholidays = [\"25.12.\"]\n").unwrap_err();
        for want in ["timezone `Mars/Olympus`", "day `xyz`", "the end comes after the start", "holiday `25.12.`"] {
            assert!(bad.contains(want), "{want}: {bad}");
        }
    }

    #[test]
    fn a_route_carries_its_runbook_link_in_what_it_sends() {
        let d = tempfile::tempdir().unwrap();
        let hook = crate::testkit::Mock::ok();
        let c = Config::parse(&format!(
            r#"
[channel.ops]
kind = "webhook"
url = "{0}/ops"
[[route]]
name = "failures"
events = ["run.failed"]
channels = ["ops"]
runbook = "https://wiki.example/runbooks/{{source}}/{{card}}?run={{run}}&x={{absent}}"
[[route]]
name = "all"
events = ["*"]
channels = ["ops"]
"#,
            hook.base()
        ))
        .unwrap();
        assert!(route_problems(&c.route, "ao", &c, true).is_empty());
        let layers = vec![Layer { family: "ao".into(), role: "ao", path: None, routes: c.route.clone() }];
        let e = Effective::with_layers(&c, layers, d.path().join("state.json"));
        // the route's link, the event's fields in it (percent-encoded), an absent field empty
        let ev = Event::new("wfen", "run.failed", Severity::Error, "r1 failed").field("run", "r 1").field("card", "nightly/full");
        assert!(e.dispatch_at(&ev, monday_10(), true).deliveries.iter().all(|d| d.ok));
        let got = hook.requests().iter().map(|r| r.body.clone()).collect::<Vec<_>>().join("\n");
        assert!(got.contains("https://wiki.example/runbooks/wfen/nightly%2Ffull?run=r%201&x="), "{got}");
        // a route without one adds nothing; an event that brings its own keeps it
        let other = Event::new("wfen", "run.done", Severity::Info, "r2 done").field("run", "r2");
        e.dispatch_at(&other, monday_10(), true);
        let own = Event::new("wfen", "run.failed", Severity::Error, "r3 failed").field("run", "r3").field("runbook", "https://own.example/rb");
        e.dispatch_at(&own, monday_10(), true);
        let all: Vec<String> = hook.requests().iter().map(|r| r.body.clone()).collect();
        assert_eq!(all.iter().filter(|r| r.contains("wiki.example")).count(), 1, "{all:?}");
        assert!(all.iter().any(|r| r.contains("https://own.example/rb")), "{all:?}");
        // what the check of a routes file refuses
        let f = FamilyRoutes::parse("[[route]]\nevents = [\"run.failed\"]\nchannels = [\"ops\"]\nrunbook = \"wiki/runbooks\"\n[[route]]\nevents = [\"x\"]\nchannels = [\"ops\"]\nrunbook = \"https://w/{card\"\n", "c").unwrap();
        let p = route_problems(&f.route, "wfen", &c, false).join("; ");
        assert!(p.contains("is no http(s) link") && p.contains("is not closed"), "{p}");
        assert_eq!(runbook_link("https://w/{kind}/{", &ev), "https://w/run.failed/{");
    }

    #[test]
    fn dispatch_keeps_the_throttle_in_the_state_file() {
        let d = tempfile::tempdir().unwrap();
        // (its channel answered nothing and the second notice was held back all the same: nobody had been told. That is
        // `a_throttle_is_given_back_when_nothing_arrived` now; here the first one arrives)
        let hook = crate::testkit::Mock::ok();
        let c = cfg_at(&hook.base());
        let wfen = layer("wfen", "family", "[[route]]\nname = \"failures\"\nevents = [\"run.failed\"]\nthrottle = \"5m\"\nchannels = [\"pd\"]\n");
        let mut layers = vec![Layer { family: "ao".into(), role: "ao", path: None, routes: c.route.clone() }];
        layers.push(wfen);
        let e = Effective::with_layers(&c, layers, d.path().join("state.json"));
        let ev = Event::new("wfen", "run.failed", Severity::Error, "x").field("run", "r1");
        let first = e.dispatch_at(&ev, monday_10(), true);
        assert!(first.deliveries.len() == 1 && first.deliveries[0].ok, "{:?}", first.deliveries);
        let second = e.dispatch_at(&ev, monday_10() + chrono::Duration::seconds(10), true);
        assert!(second.deliveries.is_empty());
        let mine = second.decisions.iter().find(|d| d.route == "wfen:failures").unwrap();
        assert!(mine.verdict.starts_with("throttled"), "{:?}", second.decisions);
        assert!(second.decisions.iter().any(|d| d.route == "ao:chatter" && d.verdict == "shadowed by wfen"));
        assert!(d.path().join("state.json").is_file());
    }

    #[test]
    fn a_failed_delivery_falls_back_is_logged_counted_and_an_escalation_opens_a_notice() {
        let d = tempfile::tempdir().unwrap();
        let good = crate::testkit::Mock::ok();
        let c = Config::parse(&format!(
            r#"
[channel.dead]
kind = "webhook"
url = "http://127.0.0.1:1/dead"
retries = 0
[channel.mail]
kind = "webhook"
url = "{0}/mail"
[channel.sms-alice]
kind = "webhook"
url = "{0}/alice"
[person.alice]
channels = ["sms-alice"]
[rota.ops]
timezone = "Europe/Berlin"
members = ["alice"]
start = "2026-11-02"
[escalation.ops]
levels = [ {{ rota = "ops" }}, {{ channels = ["mail"], after = "15m" }} ]
[[route]]
name = "failures"
events = ["run.failed"]
channels = ["dead"]
fallback = ["mail"]
escalation = "ops"
"#,
            good.base()
        ))
        .unwrap();
        let layers = vec![Layer { family: "ao".into(), role: "ao", path: None, routes: c.route.clone() }];
        let state = d.path().join("state.json");
        let e = Effective::with_layers(&c, layers, state.clone());
        let ev = Event::new("wfen", "run.failed", Severity::Error, "r1 failed").field("run", "r1");
        let out = e.dispatch_at(&ev, monday_10(), true);
        let res: Vec<(&str, bool)> = out.deliveries.iter().map(|d| (d.channel.as_str(), d.ok)).collect();
        assert_eq!(res, vec![("dead", false), ("sms-alice", true), ("mail", true)], "{:?}", out.deliveries);
        assert_eq!(out.fallback_for.get("mail").map(String::as_str), Some("dead"));
        // the log: one record per delivery, the fallback and the escalation named
        let log = crate::log::read(&d.path().join("deliveries"), 0).unwrap();
        assert_eq!(log.len(), 3);
        assert_eq!((log[0].channel.as_str(), log[0].ok, log[0].route.as_deref()), ("dead", false, Some("ao:failures")));
        assert_eq!((log[1].person.as_deref(), log[1].escalation.as_deref(), log[1].level), (Some("alice"), Some("ops"), Some(0)));
        assert_eq!((log[2].fallback_for.as_deref(), log[2].route.as_deref()), (Some("dead"), Some("ao:failures")));
        // the failure row and the open notice
        let st = State::read(&state);
        assert_eq!(st.failing["dead"].count, 1);
        assert!(!st.keeps_failing("dead"));
        let n = &st.notices[&crate::rota::notice_key("ops", "wfen.run:r1")];
        assert_eq!((n.level(), n.told[&0].person.as_deref()), (0, Some("alice")));
        // twice more: it keeps failing; the notice is not opened again
        e.dispatch_at(&ev, monday_10() + chrono::Duration::seconds(60), true);
        e.dispatch_at(&ev, monday_10() + chrono::Duration::seconds(120), true);
        let st = State::read(&state);
        assert!(st.keeps_failing("dead"));
        assert_eq!(st.notices.len(), 1);
        assert_eq!(st.notices.values().next().unwrap().opened, monday_10().timestamp());
        // an acknowledged event of the same dedup key stops the escalation
        let ack = Event::new("wfen", "run.acknowledged", Severity::Info, "seen").field("run", "r1").field("by", "alice");
        e.dispatch_at(&ack, monday_10() + chrono::Duration::seconds(180), true);
        let st = State::read(&state);
        let n = st.notices.values().next().unwrap();
        assert_eq!(n.acked.as_ref().map(|a| (a.by.as_str(), a.via.as_str())), Some(("alice", "event")));
        assert_eq!(n.due(&c.escalation["ops"], monday_10().timestamp() + 3600), None);
        // the resolution goes to everyone the notice told and closes it
        let res = Event::new("wfen", "run.resolved", Severity::Info, "fine").field("run", "r1");
        let out = e.dispatch_at(&res, monday_10() + chrono::Duration::seconds(240), true);
        assert!(out.deliveries.iter().any(|d| d.channel == "sms-alice" && d.ok), "{:?}", out.deliveries);
        assert!(!State::read(&state).notices.values().next().unwrap().open());
    }

    /// A NODE THAT TAKES NO NEW WORK is told to whoever can be told: the
    /// shipped route `hlth-admission` names every kind, so an estate with a
    /// mail or chat channel and no alertmanager hears it; a plain health
    /// check still goes to alertmanager only.
    #[test]
    fn a_node_that_takes_no_work_is_told_on_every_channel() {
        let cfg = Config::parse("[channel.mail]\nkind = \"smtp\"\nhost = \"127.0.0.1\"\nfrom = \"ao@example.com\"\nto = [\"ops@example.com\"]\n[channel.chat]\nkind = \"slack\"\nurl = \"http://127.0.0.1:1/c\"\n").unwrap();
        let layers = vec![Layer { family: "ao".into(), role: "ao", path: None, routes: defaults_layer(&cfg.route) }];
        let e = Effective::with_layers(&cfg, layers.clone(), PathBuf::from("/nonexistent/state.json"));
        let ev = Event::new("hlth", "admission.fail", Severity::Critical, "ao01 takes no new work");
        assert_eq!(sent(&e, &ev, monday_10()), vec!["chat", "mail"]);
        // a warning is no mail, and the end of something nobody was mailed about is none either
        assert_eq!(sent(&e, &Event::new("hlth", "admission.warn", Severity::Warning, "ao01 is near its limit"), monday_10()), vec!["chat"]);
        assert_eq!(sent(&e, &Event::new("hlth", "admission.pass", Severity::Info, "x").action(Action::Resolve), monday_10()), vec!["chat"]);
        assert!(sent(&e, &Event::new("hlth", "ao.check.fail", Severity::Critical, "x"), monday_10()).is_empty());
        // every kind the notifier has is one the route names
        let kinds = builtin_routes().into_iter().find(|r| r.name.as_deref() == Some("hlth-admission")).unwrap().channel_kinds;
        assert!(kinds.contains(&"smtp".to_string()) && kinds.contains(&"teams".to_string()) && kinds.iter().all(|k| !k.contains(' ')), "{kinds:?}");
        // switched off by name in hlth's own file
        let mut off = layers;
        off.push(layer("hlth", "family", "[[route]]\nname = \"hlth-admission\"\noff = true\n"));
        assert!(sent(&Effective::with_layers(&cfg, off, PathBuf::from("/nonexistent/state.json")), &ev, monday_10()).is_empty());
    }

    /// ONE MAIL PER CAUSE AND HOUR: the shipped route `hlth-admission` mails
    /// the first critical news of a cause at once; what follows within the
    /// hour, its end too, comes as one mail when the hour is over. A chat
    /// channel hears everything as it happens.
    #[test]
    fn a_cause_is_mailed_once_an_hour_and_the_rest_together() {
        let m = crate::testkit::Mock::ok();
        let cfg = Config::parse(&format!("[channel.mail]\nkind = \"smtp\"\nhost = \"127.0.0.1\"\nfrom = \"ao@example.com\"\nto = [\"ops@example.com\"]\n[channel.chat]\nkind = \"webhook\"\nurl = \"{}\"\nretries = 0\n", m.url("/c"))).unwrap();
        let layers = vec![Layer { family: "ao".into(), role: "ao", path: None, routes: defaults_layer(&cfg.route) }];
        let e = Effective::with_layers(&cfg, layers, PathBuf::from("/nonexistent/state.json"));
        let mut st = State::default();
        let at = |min: i64| monday_10() + chrono::Duration::minutes(min);
        let ev = |kind: &str, sev: Severity, cause: &str| {
            let v = Event::new("hlth", kind, sev, &format!("ao01 {kind}")).dedup(&format!("hlth.admission:ao01:{cause}"));
            if kind == "admission.pass" { v.action(Action::Resolve) } else { v }
        };
        let mut told = |ev: &Event, min: i64| e.decide(ev, at(min), &mut st, true).into_iter().flat_map(|d| d.channels).collect::<Vec<_>>();
        let (fail, pass) = (ev("admission.fail", Severity::Critical, "admission"), ev("admission.pass", Severity::Info, "admission"));
        assert_eq!(told(&fail, 0), ["chat", "mail"]);
        assert_eq!(told(&pass, 10), ["chat"], "the end waits for the hour");
        assert_eq!(told(&fail, 20), ["chat"]);
        assert_eq!(told(&ev("admission.fail", Severity::Critical, "other"), 21), ["chat", "mail"], "another cause has its own hour");
        assert_eq!(told(&ev("admission.warn", Severity::Warning, "node:disk:/"), 22), ["chat"]);
        assert_eq!(told(&ev("admission.pass", Severity::Info, "node:disk:/"), 23), ["chat"], "nobody was mailed that it began");
        assert_eq!(st.digests.len(), 1, "{:?}", st.digests);
        let d = st.digests.values().next().unwrap().clone();
        assert_eq!((d.items.len(), d.due, d.channels.clone()), (2, at(60).timestamp(), vec!["mail".to_string()]));
        assert!(d.event().title.starts_with("2 more messages: "), "{}", d.event().title);
        // after the hour the end is mailed at once, and only once
        let mut st = State::default();
        let mut told = |ev: &Event, min: i64| e.decide(ev, at(min), &mut st, true).into_iter().flat_map(|d| d.channels).collect::<Vec<_>>();
        assert_eq!(told(&fail, 0), ["chat", "mail"]);
        assert_eq!(told(&pass, 90), ["chat", "mail"]);
        assert_eq!(told(&pass, 200), ["chat"]);
    }

    /// A route with an escalation of its own channels and nobody at level 0;
    /// `more` goes to the front of the file.
    fn escalating(level0: &str, more: &str, dir: &Path) -> (Config, crate::testkit::Mock, PathBuf) {
        let m = crate::testkit::Mock::ok();
        let c = Config::parse(&format!(
            "[channel.boss]\nkind = \"webhook\"\nurl = \"{}\"\nretries = 0\n[channel.dead]\nkind = \"webhook\"\nurl = \"http://127.0.0.1:1/x\"\nretries = 0\n{more}\n[person.alice]\nchannels = []\n[rota.empty]\ntimezone = \"Europe/Berlin\"\nmembers = [\"alice\"]\nstart = \"2026-11-02\"\n[escalation.ops]\nlevels = [ {{ {level0} }}, {{ channels = [\"boss\"], after = \"15m\" }} ]\n[[route]]\nname = \"failures\"\nevents = [\"run.failed\"]\nescalation = \"ops\"\nthrottle = \"1h\"\n",
            m.url("/boss")
        ))
        .unwrap();
        (c, m, dir.join("state.json"))
    }

    fn failed_run() -> Event {
        Event::new("wfen", "run.failed", Severity::Error, "r1 failed").field("run", "r1")
    }

    // tests: send, escalate notices
    #[test]
    fn an_escalation_whose_first_level_reaches_nobody_goes_on_to_the_next() {
        let d = tempfile::tempdir().unwrap();
        let (mut c, m, state) = escalating("rota = \"empty\"", "", d.path());
        // the person on duty left; nobody took the name out of the rota
        c.person.clear();
        let layers = vec![Layer { family: "ao".into(), role: "ao", path: None, routes: c.route.clone() }];
        let e = Effective::with_layers(&c, layers, state.clone());
        let out = e.dispatch_at(&failed_run(), monday_10(), true);
        assert!(out.deliveries.is_empty() && out.decisions[0].verdict.starts_with("escalation ops:"), "{:?}", out.decisions);
        let rows = crate::rota::escalate(&c, &state, monday_10() + chrono::Duration::minutes(15), false);
        assert_eq!(rows.iter().map(|r| (r.level, r.action.as_str())).collect::<Vec<_>>(), [(1, "escalated")]);
        assert_eq!(m.requests().len(), 1);
        // it is over: nobody is told after that, though level 0 told no channel
        let end = Event::new("wfen", "run.resolved", Severity::Info, "fine").field("run", "r1");
        e.dispatch_at(&end, monday_10() + chrono::Duration::minutes(20), true);
        assert!(!State::read(&state).notices.values().next().unwrap().open());
    }

    // tests: send
    #[test]
    fn a_throttle_is_given_back_when_nothing_arrived() {
        let d = tempfile::tempdir().unwrap();
        let (c, _m, state) = escalating("channels = [\"dead\"]", "", d.path());
        let layers = vec![Layer { family: "ao".into(), role: "ao", path: None, routes: c.route.clone() }];
        let e = Effective::with_layers(&c, layers, state.clone());
        assert!(!e.dispatch_at(&failed_run(), monday_10(), true).deliveries[0].ok);
        assert!(State::read(&state).notices.values().next().unwrap().told[&0].unreached);
        let again = e.dispatch_at(&failed_run(), monday_10() + chrono::Duration::minutes(1), true);
        assert_eq!(again.deliveries.len(), 1, "not held back: {:?}", again.decisions);
    }

    // tests: send
    #[test]
    fn a_message_brought_by_two_programs_at_once_is_sent_once() {
        let d = tempfile::tempdir().unwrap();
        let (c, m, state) = escalating("channels = [\"boss\"]", "", d.path());
        let mut ev = failed_run();
        ev.id = Some("m1".into());
        let sent: usize = std::thread::scope(|s| {
            let go: Vec<_> = (0..6)
                .map(|_| {
                    s.spawn(|| {
                        let layers = vec![Layer { family: "ao".into(), role: "ao", path: None, routes: c.route.clone() }];
                        Effective::with_layers(&c, layers, state.clone()).dispatch_at(&ev, monday_10(), true).deliveries.len()
                    })
                })
                .collect();
            go.into_iter().map(|h| h.join().unwrap()).sum()
        });
        assert_eq!((sent, m.requests().len()), (1, 1));
    }

    // tests: send, deliver digests
    #[test]
    fn a_digest_for_people_reaches_each_of_them_with_their_own() {
        let (port, got) = mail_server("");
        let dir = tempfile::tempdir().unwrap();
        let c = desk_cfg(port, "digest = \"5m\"\n");
        let mut e = eff(&c, vec![]);
        e.state_path = dir.path().join("state.json");
        let now = Utc::now();
        for (who, id) in [("anna", "d1"), ("bob", "d2")] {
            let mut ev = opened(who, "");
            ev.id = Some(id.into());
            e.dispatch_at(&ev, now, true);
        }
        let sent = crate::digest::deliver_due(&c, &e.state_path, now + chrono::Duration::minutes(6), false);
        assert_eq!(sent.iter().map(|s| (s.events, s.ok)).collect::<Vec<_>>(), [(1, true), (1, true)], "{sent:?}");
        let mut to = got.lock().unwrap().clone();
        to.sort();
        assert_eq!(to, ["anna@example.org", "bob@example.org"]);
        assert!(!format!("{sent:?}").contains("@example.org"));
    }
}
