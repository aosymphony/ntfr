//! THE DELIVERY LOG: one record per delivery the notifier made — the
//! event, the route that took it, the channel, whether the far end took it
//! and what it said, and the channel a fallback delivery stood in for.
//!
//! The records lie beside the state file, in `deliveries/` (`AO_NOTIFY_LOG`
//! names another directory): one JSON line each, one file per UTC day
//! (`deliveries-YYYY-MM-DD.jsonl`), appended; files older than
//! `AO_NOTIFY_LOG_DAYS` days (default 30) are removed when a new day's
//! file is begun. A record never holds a secret: the detail is what the far
//! end answered or why it failed, as the delivery reports it.
//!
//! THE EVENT LOG ([`append_event`]): the events themselves, sent to somebody
//! or not, of the families `AO_NOTIFY_EVENT_FAMILIES` names (default: the
//! parts of enterprise asset management) — in `events/` beside the state
//! file, one JSON line each in the correlator's event form (`{id, at,
//! attrs}`), kept as long as the deliveries. Other families' events are not
//! kept: their facts may be somebody's alone (an invitation link).

use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{Delivery, Event};

/// One delivery.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Record {
    /// RFC 3339 UTC
    pub at: String,
    /// unix seconds
    pub unix: i64,
    pub event: String,
    pub severity: String,
    pub action: String,
    pub dedup_key: String,
    /// what the event is about (`trigger/asset` of a moni problem)
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub subject: String,
    /// the route that sent it; `None` = a channel named by the caller
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub route: Option<String>,
    pub channel: String,
    pub kind: String,
    pub ok: bool,
    pub detail: String,
    /// a fallback delivery: the channel that failed before it
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_for: Option<String>,
    /// an escalation's delivery: the policy and its level
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub escalation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<usize>,
    /// the person on duty an escalation level reached
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub person: Option<String>,
}

impl Record {
    pub fn of(ev: &Event, d: &Delivery, route: Option<&str>, now: chrono::DateTime<chrono::Utc>) -> Self {
        Record {
            at: now.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            unix: now.timestamp(),
            event: ev.name(),
            severity: ev.severity.word().into(),
            action: ev.action.word().into(),
            dedup_key: ev.dedup_key(),
            subject: ev.subject(),
            route: route.map(str::to_string),
            channel: d.channel.clone(),
            kind: d.kind.clone(),
            ok: d.ok,
            detail: d.detail.clone(),
            fallback_for: None,
            escalation: None,
            level: None,
            person: None,
        }
    }
}

/// The log directory of a state file: `AO_NOTIFY_LOG`, else `deliveries/`
/// beside it.
pub fn dir_of(state_path: &Path) -> PathBuf {
    match std::env::var("AO_NOTIFY_LOG").ok().filter(|p| !p.trim().is_empty()) {
        Some(p) => PathBuf::from(crate::expand(&p)),
        None => state_path.parent().map(Path::to_path_buf).unwrap_or_default().join("deliveries"),
    }
}

/// How many days of files are kept (`AO_NOTIFY_LOG_DAYS`, default 30).
pub fn keep_days() -> i64 {
    std::env::var("AO_NOTIFY_LOG_DAYS").ok().and_then(|v| v.trim().parse().ok()).filter(|d: &i64| *d > 0).unwrap_or(30)
}

fn file_of(dir: &Path, what: &str, day: chrono::NaiveDate) -> PathBuf {
    dir.join(format!("{what}-{}.jsonl", day.format("%Y-%m-%d")))
}

/// The families whose events are kept when `AO_NOTIFY_EVENT_FAMILIES` is
/// not set.
pub const EVENT_FAMILIES: &str = "plnt,aspm,asrm,mntc,work,wlph";

/// Are the events of `family` kept, by the list `families` (separated by
/// commas; `none` = no family's)?
pub fn keeps_events(families: &str, family: &str) -> bool {
    families.split(',').any(|f| f.trim() == family) && family != "none"
}

/// The directory of the event log of a state file: `AO_NOTIFY_EVENTS`,
/// else `events/` beside it.
pub fn events_dir_of(state_path: &Path) -> PathBuf {
    match std::env::var("AO_NOTIFY_EVENTS").ok().filter(|p| !p.trim().is_empty()) {
        Some(p) => PathBuf::from(crate::expand(&p)),
        None => state_path.parent().map(Path::to_path_buf).unwrap_or_default().join("events"),
    }
}

/// The event as a line of the event log: its id (the caller's message id,
/// else the time and the process), its time, and its facts flat.
pub fn event_line(ev: &Event, now: chrono::DateTime<chrono::Utc>) -> serde_json::Value {
    let mut attrs = ev.fields.clone();
    for (k, v) in [("event", ev.name()), ("family", ev.source.clone()), ("severity", ev.severity.word().to_string()), ("action", ev.action.word().to_string()), ("title", ev.title.clone()), ("dedup_key", ev.dedup_key())] {
        attrs.insert(k.to_string(), v);
    }
    let id = ev.id.clone().unwrap_or_else(|| format!("{}-{}", now.format("%Y%m%dT%H%M%S%.9f"), std::process::id()));
    serde_json::json!({ "id": id, "at": ev.at, "attrs": attrs })
}

/// Keep the event in the day's file of the event log.
pub fn append_event(dir: &Path, ev: &Event, now: chrono::DateTime<chrono::Utc>) -> Result<(), String> {
    append_text(dir, "events", now.date_naive(), &format!("{}\n", event_line(ev, now)))
}

/// Append the records to the day's file of their time; begun anew, the
/// files past [`keep_days`] go.
pub fn append(dir: &Path, recs: &[Record]) -> Result<(), String> {
    if recs.is_empty() {
        return Ok(());
    }
    let day = chrono::DateTime::from_timestamp(recs[0].unix, 0).unwrap_or_default().date_naive();
    let mut text = String::new();
    for r in recs {
        text.push_str(&serde_json::to_string(r).map_err(|e| e.to_string())?);
        text.push('\n');
    }
    append_text(dir, "deliveries", day, &text)
}

/// Append lines to the day's file `<what>-<day>.jsonl`; begun anew, the
/// files past [`keep_days`] go.
fn append_text(dir: &Path, what: &str, day: chrono::NaiveDate, text: &str) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let f = file_of(dir, what, day);
    let fresh = !f.exists();
    // one write per call: lines of two writers never interleave (O_APPEND)
    std::fs::OpenOptions::new().create(true).append(true).open(&f).and_then(|mut h| h.write_all(text.as_bytes())).map_err(|e| format!("{}: {e}", f.display()))?;
    if fresh {
        prune(dir, what, day, keep_days());
    }
    Ok(())
}

/// Remove the day files `<what>-<day>.jsonl` older than `days` before `today`.
pub fn prune(dir: &Path, what: &str, today: chrono::NaiveDate, days: i64) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let Some(d) = name.strip_prefix(what).and_then(|s| s.strip_prefix('-')).and_then(|s| s.strip_suffix(".jsonl")) else { continue };
        if let Ok(d) = chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d") {
            if (today - d).num_days() > days {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

/// The records since `since` (unix seconds), oldest first. A line that
/// does not parse is skipped.
pub fn read(dir: &Path, since: i64) -> Result<Vec<Record>, String> {
    let mut files: Vec<PathBuf> = match std::fs::read_dir(dir) {
        Ok(rd) => rd.flatten().map(|e| e.path()).filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("deliveries-") && n.ends_with(".jsonl"))).collect(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("{}: {e}", dir.display())),
    };
    files.sort();
    let since_day = chrono::DateTime::from_timestamp(since, 0).unwrap_or_default().date_naive();
    let mut out = Vec::new();
    for f in files {
        let day = f.file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_prefix("deliveries-")).and_then(|n| n.strip_suffix(".jsonl")).and_then(|d| chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").ok());
        if day.is_some_and(|d| d < since_day) {
            continue;
        }
        let text = std::fs::read_to_string(&f).map_err(|e| format!("{}: {e}", f.display()))?;
        out.extend(text.lines().filter_map(|l| serde_json::from_str::<Record>(l).ok()).filter(|r| r.unix >= since));
    }
    out.sort_by_key(|r| r.unix);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Severity;

    fn d(ch: &str, ok: bool) -> Delivery {
        Delivery { channel: ch.into(), kind: "webhook".into(), ok, detail: if ok { "http 200".into() } else { "http 503".into() } }
    }

    // tests: list deliveries
    #[test]
    fn records_are_appended_per_day_read_back_since_and_old_days_pruned() {
        let t = tempfile::tempdir().unwrap();
        let ev = Event::new("wfen", "run.failed", Severity::Error, "r1 failed").field("run", "r1");
        let at = |s: &str| chrono::DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&chrono::Utc);
        append(t.path(), &[Record::of(&ev, &d("mail", true), Some("failures"), at("2026-12-01T10:00:00Z"))]).unwrap();
        append(t.path(), &[Record::of(&ev, &d("chat", false), Some("failures"), at("2026-12-14T10:00:00Z")), Record::of(&ev, &d("mail", true), None, at("2026-12-14T10:00:01Z"))]).unwrap();
        // the first day's file is older than 30 days? no — 13 days: kept
        assert_eq!(read(t.path(), 0).unwrap().len(), 3);
        let recent = read(t.path(), at("2026-12-10T00:00:00Z").timestamp()).unwrap();
        assert_eq!(recent.len(), 2);
        assert_eq!((recent[0].channel.as_str(), recent[0].ok, recent[0].route.as_deref()), ("chat", false, Some("failures")));
        assert_eq!(recent[0].dedup_key, "wfen.run:r1");
        prune(t.path(), "events", at("2027-01-05T00:00:00Z").date_naive(), 30);
        assert_eq!(read(t.path(), 0).unwrap().len(), 3, "the deliveries are not the events' to remove");
        prune(t.path(), "deliveries", at("2027-01-05T00:00:00Z").date_naive(), 30);
        assert_eq!(read(t.path(), 0).unwrap().len(), 2, "the 2026-12-01 file is past 30 days");
    }

    // tests: send
    #[test]
    fn an_event_is_kept_in_the_correlators_form_for_the_families_named_only() {
        let t = tempfile::tempdir().unwrap();
        let now = chrono::DateTime::parse_from_rfc3339("2026-12-14T10:00:00Z").unwrap().with_timezone(&chrono::Utc);
        let ev = Event::new("mntc", "plan.due", Severity::Warning, "plan PL-1 due").text("a body is not kept").field("position", "PH1-P01").field("record", "PL-1");
        append_event(t.path(), &ev, now).unwrap();
        append_event(t.path(), &ev, now + chrono::Duration::nanoseconds(1)).unwrap();
        let text = std::fs::read_to_string(t.path().join("events-2026-12-14.jsonl")).unwrap();
        let rows: Vec<serde_json::Value> = text.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        assert_eq!(rows.len(), 2);
        assert_ne!(rows[0]["id"], rows[1]["id"]);
        let a = &rows[0]["attrs"];
        assert_eq!((a["event"].as_str(), a["family"].as_str(), a["severity"].as_str(), a["position"].as_str(), a["title"].as_str()), (Some("mntc.plan.due"), Some("mntc"), Some("warning"), Some("PH1-P01"), Some("plan PL-1 due")));
        assert!(!text.contains("a body is not kept") && rows[0]["at"].as_str() == Some(ev.at.as_str()));
        assert!(keeps_events(EVENT_FAMILIES, "work") && !keeps_events(EVENT_FAMILIES, "usrm") && !keeps_events("none", "none") && keeps_events("moni, work", "moni"));
    }
}
