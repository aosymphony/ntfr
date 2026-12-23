//! SILENCES, MAINTENANCE WINDOWS AND INHIBITION: what holds a notification
//! back before any route sends it, for every family's events.
//!
//! - A SILENCE (`aoex ntfr add silence`, `list silences`, `remove silence`)
//!   holds back the events it matches for a while: an event glob and field
//!   matchers (`asset=db*`), from … to. Kept beside the notifier's state
//!   (`$AO_DATA/state/ntfr/silences.json`); an ended one is kept 30 days, to
//!   be shown.
//! - A MAINTENANCE WINDOW of moni (`aoex moni create maintenance-window`,
//!   moni's `$AO_HOME/config/moni/maintenance.yaml`, the setting
//!   `moni.watch.maintenance`) holds back every family's events about an
//!   asset it covers while it lasts: the event's `asset` field, else its
//!   `host`, `node` or `target` field, else the host that raised it, starts
//!   with the window's asset prefix. Read only; moni keeps the file.
//! - INHIBITION (`[[inhibit]]` in the central file): while an alert of the
//!   `source` events with at least `source_min_severity` is open, the
//!   `target` events with the same values of the `equal` fields are held
//!   back (a node down holds back the warnings of its disks).
//!
//! A resolution is never held back: what was opened is always closed. A
//! held-back event is said in the dispatch (`silenced by sil-3`, `in
//! maintenance (moni window mw-1)`, `inhibited by moni.problem:node/h1`:
//! `aoex ntfr send` and `routes --event` show it) — nothing is sent.

use std::path::{Path, PathBuf};

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};

use crate::routes::{event_matches, glob};
use crate::state::State;
use crate::{Action, Event, Severity};

// ── silences ───────────────────────────────────────────────────────────

/// One silence (times RFC 3339, UTC).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Silence {
    pub id: String,
    /// event globs (`moni.problem.*`, `run.failed`); empty = every event
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub events: Vec<String>,
    /// `field=glob` — every one must match
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub matchers: Vec<String>,
    pub from: String,
    pub to: String,
    pub by: String,
    pub at: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub comment: String,
}

const KEPT_DAYS: i64 = 30;

fn t(s: &str) -> Result<DateTime<Utc>, String> {
    DateTime::parse_from_rfc3339(s).map(|t| t.with_timezone(&Utc)).map_err(|e| format!("`{s}`: an RFC 3339 time, e.g. 2026-12-24T08:00:00Z ({e})"))
}

impl Silence {
    /// Does it hold `ev` back at `now`?
    pub fn holds(&self, ev: &Event, now: DateTime<Utc>) -> bool {
        let (Ok(from), Ok(to)) = (t(&self.from), t(&self.to)) else { return false };
        if now < from || now >= to {
            return false;
        }
        if !self.events.is_empty() && !self.events.iter().any(|p| event_matches(p, &ev.source, &ev.kind)) {
            return false;
        }
        self.matchers.iter().all(|m| match m.split_once('=') {
            Some((k, g)) => ev.fields.get(k.trim()).is_some_and(|v| glob(g.trim(), v)),
            None => false,
        })
    }
    /// `active` · `planned` · `ended`
    pub fn state(&self, now: DateTime<Utc>) -> &'static str {
        match (t(&self.from), t(&self.to)) {
            (Ok(f), _) if now < f => "planned",
            (_, Ok(e)) if now >= e => "ended",
            _ => "active",
        }
    }
}

/// The file: beside the notifier's state.
pub fn path() -> PathBuf {
    crate::state::path().with_file_name("silences.json")
}

/// Every silence kept, newest first; no file = none.
pub fn load(p: &Path) -> Result<Vec<Silence>, String> {
    match std::fs::read(p) {
        Ok(b) => serde_json::from_slice(&b).map_err(|e| format!("{}: {e}", p.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(format!("{}: {e}", p.display())),
    }
}

fn change<T>(p: &Path, f: impl FnOnce(&mut Vec<Silence>) -> Result<T, String>) -> Result<T, String> {
    let say = |e: std::io::Error| format!("{}: {e}", p.display());
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(say)?;
    }
    let lock = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(p.with_extension("json.lock")).map_err(say)?;
    lock.lock().map_err(say)?;
    let mut all = load(p)?;
    let out = f(&mut all)?;
    let tmp = p.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(&all).map_err(|e| e.to_string())?).map_err(say)?;
    std::fs::rename(&tmp, p).map_err(say)?;
    Ok(out)
}

/// A silence checked (times in order, not over, matchers `field=glob`,
/// something to match) — its `id` empty.
pub fn check(s: &Silence, now: DateTime<Utc>) -> Result<(), String> {
    let (from, to) = (t(&s.from).map_err(|e| format!("--from {e}"))?, t(&s.to).map_err(|e| format!("--to {e}"))?);
    if to <= from {
        return Err(format!("--to {}: not after --from {}", s.to, s.from));
    }
    if to <= now {
        return Err(format!("--to {}: over already", s.to));
    }
    if s.events.is_empty() && s.matchers.is_empty() {
        return Err("a silence names --event or --match (it would hold back everything)".into());
    }
    for m in &s.matchers {
        if m.split_once('=').is_none_or(|(k, _)| k.trim().is_empty()) {
            return Err(format!("--match {m}: FIELD=GLOB"));
        }
    }
    Ok(())
}

/// Put a silence in; it gets the next `sil-<n>`.
pub fn add(p: &Path, mut s: Silence, now: DateTime<Utc>) -> Result<Silence, String> {
    check(&s, now)?;
    change(p, |all| {
        let n = all.iter().filter_map(|x| x.id.strip_prefix("sil-")?.parse::<u64>().ok()).max().unwrap_or(0) + 1;
        s.id = format!("sil-{n}");
        let keep = now - Duration::days(KEPT_DAYS);
        all.retain(|x| t(&x.to).is_ok_and(|e| e >= keep));
        all.insert(0, s.clone());
        Ok(s)
    })
}

/// Take a silence out (it ends now); the one taken out.
pub fn remove(p: &Path, id: &str) -> Result<Silence, String> {
    change(p, |all| {
        let i = all.iter().position(|x| x.id == id).ok_or_else(|| format!("--id {id}: no such silence (`aoex ntfr list silences`)"))?;
        Ok(all.remove(i))
    })
}

// ── moni's maintenance windows (read only) ──────────────────────────────

/// A window as moni's file keeps it (the fields ntfr reads).
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Window {
    pub id: String,
    pub asset_prefix: String,
    pub from: DateTime<Utc>,
    pub to: DateTime<Utc>,
    /// `once` (default) | `daily` | `weekly`
    #[serde(default)]
    pub every: Option<String>,
    #[serde(default)]
    pub until: Option<DateTime<Utc>>,
}

impl Window {
    /// Does an occurrence cover `now`?
    pub fn covers(&self, now: DateTime<Utc>) -> bool {
        if now < self.from || self.until.is_some_and(|u| now >= u + (self.to - self.from)) {
            return false;
        }
        let period = match self.every.as_deref().unwrap_or("once") {
            "daily" => Duration::days(1),
            "weekly" => Duration::weeks(1),
            _ => return now < self.to,
        };
        let k = (now - self.from).num_seconds() / period.num_seconds();
        let start = self.from + period * k as i32;
        self.until.is_none_or(|u| start < u) && now < start + (self.to - self.from)
    }
}

/// moni's maintenance file: `AO_MONI_WATCH_MAINTENANCE` (`none` = none),
/// else `$AO_HOME/config/moni/maintenance.yaml`.
pub fn maintenance_file() -> Option<PathBuf> {
    match std::env::var("AO_MONI_WATCH_MAINTENANCE").ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty()) {
        Some(v) if v == "none" => None,
        Some(v) => Some(PathBuf::from(v)),
        None => Some(crate::roots().home().join("config").join("moni").join("maintenance.yaml")),
    }
}

/// The windows of moni's file; none, or a file that cannot be read, = none
/// (said on stderr: a notification is never held back by a broken file).
pub fn load_windows(p: &Path) -> Vec<Window> {
    match std::fs::read_to_string(p) {
        Ok(t) if t.trim().is_empty() => Vec::new(),
        Ok(t) => serde_yaml::from_str(&t).unwrap_or_else(|e| {
            eprintln!("moni's maintenance windows are not honoured: {}: {e}", p.display());
            Vec::new()
        }),
        Err(_) => Vec::new(),
    }
}

/// What the event is about, for a maintenance window: its `asset`, `host`,
/// `node` or `target` field, else the host that raised it.
pub fn asset_of(ev: &Event) -> &str {
    ["asset", "host", "node", "target"].iter().find_map(|k| ev.fields.get(*k)).map(String::as_str).unwrap_or(&ev.host)
}

// ── inhibition ─────────────────────────────────────────────────────────

/// `[[inhibit]]` of the central file.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Inhibit {
    /// the events that hold others back (globs)
    pub source: Vec<String>,
    #[serde(default = "critical")]
    pub source_min_severity: Severity,
    /// the events held back (globs)
    pub target: Vec<String>,
    /// the fields whose values source and target share; empty = none needed
    #[serde(default)]
    pub equal: Vec<String>,
}

fn critical() -> Severity {
    Severity::Critical
}

impl Inhibit {
    pub fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.source.is_empty() {
            out.push("names no `source` events".into());
        }
        if self.target.is_empty() {
            out.push("names no `target` events".into());
        }
        out
    }
}

/// An open alert inhibition reads (kept in the state while inhibit rules exist).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Active {
    pub event: String,
    pub severity: Severity,
    #[serde(default)]
    pub fields: std::collections::BTreeMap<String, String>,
    /// unix seconds
    pub at: i64,
}

/// How long an open alert holds others back without its resolution.
const ACTIVE_SECS: i64 = 86_400;

/// Keep the open alerts inhibition reads: a trigger in, its resolution out.
pub fn track(st: &mut State, ev: &Event, now: i64) {
    let key = ev.dedup_key();
    match ev.action {
        Action::Trigger => {
            st.active.insert(key, Active { event: ev.name(), severity: ev.severity, fields: ev.fields.clone(), at: now });
        }
        Action::Resolve => {
            st.active.remove(&key);
        }
    }
    st.active.retain(|_, a| now - a.at < ACTIVE_SECS);
    st.dirty = true;
}

fn split(name: &str) -> (&str, &str) {
    name.split_once('.').unwrap_or((name, ""))
}

/// The open alert that inhibits `ev`, by its dedup key.
pub fn inhibited_by(rules: &[Inhibit], st: &State, ev: &Event) -> Option<String> {
    let me = ev.dedup_key();
    for r in rules.iter().filter(|r| r.target.iter().any(|p| event_matches(p, &ev.source, &ev.kind))) {
        for (k, a) in st.active.iter().filter(|(k, _)| **k != me) {
            let (s, kd) = split(&a.event);
            if a.severity >= r.source_min_severity && r.source.iter().any(|p| event_matches(p, s, kd)) && r.equal.iter().all(|f| ev.fields.get(f).is_some_and(|v| a.fields.get(f) == Some(v))) {
                return Some(k.clone());
            }
        }
    }
    None
}

/// Why `ev` is held back now, if it is: a silence, a maintenance window, an
/// inhibiting alert. A resolution never is.
pub fn held_back(cfg: &crate::Config, st: &State, ev: &Event, now: DateTime<Utc>) -> Option<String> {
    if ev.action == Action::Resolve {
        return None;
    }
    if let Some(s) = cfg.silences.iter().find(|s| s.holds(ev, now)) {
        return Some(format!("silenced by {}", s.id));
    }
    let asset = asset_of(ev);
    if let Some(w) = cfg.maintenance.iter().find(|w| !w.asset_prefix.is_empty() && asset.starts_with(&w.asset_prefix) && w.covers(now)) {
        return Some(format!("in maintenance (moni window {})", w.id));
    }
    inhibited_by(&cfg.inhibit, st, ev).map(|k| format!("inhibited by {k}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> DateTime<Utc> {
        t(s).unwrap()
    }
    fn sil(events: &[&str], matchers: &[&str], from: &str, to: &str) -> Silence {
        Silence { id: String::new(), events: events.iter().map(|s| s.to_string()).collect(), matchers: matchers.iter().map(|s| s.to_string()).collect(), from: from.into(), to: to.into(), by: "alice".into(), at: String::new(), comment: String::new() }
    }

    // tests: add silence, remove silence, list silences
    #[test]
    fn a_silence_holds_back_what_it_matches_for_its_time_and_is_taken_out() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("silences.json");
        let now = at("2026-12-23T10:00:00Z");
        for (bad, why) in [
            (sil(&[], &[], "2026-12-23T10:00:00Z", "2026-12-23T12:00:00Z"), "hold back everything"),
            (sil(&["run.failed"], &[], "2026-12-23T12:00:00Z", "2026-12-23T11:00:00Z"), "not after"),
            (sil(&["run.failed"], &[], "2026-12-23T08:00:00Z", "2026-12-23T09:00:00Z"), "over already"),
            (sil(&["run.failed"], &["asset"], "2026-12-23T10:00:00Z", "2026-12-23T12:00:00Z"), "FIELD=GLOB"),
            (sil(&["run.failed"], &[], "tomorrow", "2026-12-23T12:00:00Z"), "RFC 3339"),
        ] {
            assert!(add(&p, bad, now).unwrap_err().contains(why));
        }
        let s = add(&p, sil(&["moni.problem.*"], &["asset=db*"], "2026-12-23T10:00:00Z", "2026-12-23T12:00:00Z"), now).unwrap();
        assert_eq!(s.id, "sil-1");
        let ev = |asset: &str| Event::new("moni", "problem.opened", Severity::Critical, "x").field("asset", asset);
        assert!(s.holds(&ev("db1"), now) && !s.holds(&ev("web1"), now));
        assert!(!s.holds(&ev("db1"), at("2026-12-23T12:00:00Z")), "ended");
        assert!(!s.holds(&Event::new("wfen", "run.failed", Severity::Error, "x").field("asset", "db1"), now), "another event");
        assert_eq!((s.state(now), s.state(at("2026-12-23T09:00:00Z")), s.state(at("2026-12-24T00:00:00Z"))), ("active", "planned", "ended"));
        let mut cfg = crate::Config::default();
        cfg.silences = load(&p).unwrap();
        assert_eq!(held_back(&cfg, &State::default(), &ev("db1"), now).as_deref(), Some("silenced by sil-1"));
        assert_eq!(held_back(&cfg, &State::default(), &ev("db1").action(Action::Resolve), now), None, "a resolution passes");
        assert_eq!(remove(&p, "sil-1").unwrap().id, "sil-1");
        assert!(remove(&p, "sil-1").unwrap_err().contains("no such silence"));
        assert_eq!(add(&p, sil(&["x.y"], &[], "2026-12-23T10:00:00Z", "2026-12-23T12:00:00Z"), now).unwrap().id, "sil-1");
    }

    // tests: send
    #[test]
    fn moni_maintenance_windows_hold_back_every_familys_events_about_their_assets() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("maintenance.yaml");
        std::fs::write(&p, "- id: mw-1\n  asset_prefix: stor#fas\n  from: 2026-12-23T09:00:00Z\n  to: 2026-12-23T11:00:00Z\n- id: mw-2\n  asset_prefix: ao03\n  from: 2026-12-01T02:00:00Z\n  to: 2026-12-01T03:00:00Z\n  every: daily\n  comment: patching\n").unwrap();
        let mut cfg = crate::Config::default();
        cfg.maintenance = load_windows(&p);
        let st = State::default();
        let prot = Event::new("prot", "run.failed", Severity::Error, "backup failed").field("asset", "stor#fas1");
        assert_eq!(held_back(&cfg, &st, &prot, at("2026-12-23T10:00:00Z")).as_deref(), Some("in maintenance (moni window mw-1)"));
        assert_eq!(held_back(&cfg, &st, &prot, at("2026-12-23T11:00:00Z")), None);
        let mut wfen = Event::new("wfen", "run.failed", Severity::Error, "run failed");
        wfen.host = "ao03".into();
        assert!(held_back(&cfg, &st, &wfen, at("2026-12-22T02:30:00Z")).is_some(), "daily, by the raising host");
        assert!(held_back(&cfg, &st, &wfen, at("2026-12-22T03:30:00Z")).is_none());
        assert!(held_back(&cfg, &st, &wfen.clone().field("asset", "web1"), at("2026-12-22T02:30:00Z")).is_none(), "the asset field decides");
        std::fs::write(&p, "not: [yaml").unwrap();
        assert!(load_windows(&p).is_empty(), "a broken file holds nothing back");
    }

    // tests: send
    #[test]
    fn a_critical_alert_inhibits_the_warnings_of_its_asset_until_it_resolves() {
        let cfg = crate::Config::parse("[[inhibit]]\nsource = [\"moni.problem.*\"]\ntarget = [\"moni.problem.*\", \"run.failed\"]\nequal = [\"asset\"]\n").unwrap();
        let mut st = State::default();
        let down = Event::new("moni", "problem.opened", Severity::Critical, "node down").field("trigger", "down").field("asset", "h1");
        let disk = Event::new("moni", "problem.opened", Severity::Warning, "disk").field("trigger", "disk").field("asset", "h1");
        let other = Event::new("moni", "problem.opened", Severity::Warning, "disk").field("trigger", "disk").field("asset", "h2");
        let now = at("2026-12-23T10:00:00Z");
        track(&mut st, &down, now.timestamp());
        assert_eq!(held_back(&cfg, &st, &disk, now).as_deref(), Some("inhibited by moni.problem:down/h1"));
        assert_eq!(held_back(&cfg, &st, &other, now), None, "another asset");
        assert_eq!(held_back(&cfg, &st, &down, now), None, "never itself");
        track(&mut st, &down.clone().action(Action::Resolve), now.timestamp());
        assert_eq!(held_back(&cfg, &st, &disk, now), None, "resolved: no longer");
        assert!(crate::Config::parse("[[inhibit]]\nsource = []\ntarget = []\n").unwrap_err().contains("names no `source` events"));
    }
}
