//! `add silence`, `remove silence`, `list silences` ([`ntfr_lib::silence`])
//! and `deliver digests` ([`ntfr_lib::digest`]).

use std::path::Path;
use std::process::ExitCode;

use chrono::{DateTime, Utc};
use clap::Subcommand;
use ntfr_lib::silence::{self, Silence};
use serde_json::json;

/// `add silence`'s parameters.
#[derive(clap::Args)]
pub struct AddSilence {
    /// An event glob it holds back (`moni.problem.*`, `run.failed`). Repeatable; none = every event its --match takes.
    #[arg(long = "event", value_name = "NOTIFY_EVENT")]
    pub events: Vec<String>,
    /// FIELD=GLOB: a field of the event that must match (`asset=db*`). Repeatable; every one must match.
    #[arg(long = "match", value_name = "SILENCE_MATCH")]
    pub matchers: Vec<String>,
    /// The start (RFC 3339); empty = now.
    #[arg(long, value_name = "SILENCE_FROM")]
    pub from: Option<String>,
    /// The end (RFC 3339); or give --for.
    #[arg(long, value_name = "SILENCE_TO", conflicts_with = "duration")]
    pub to: Option<String>,
    /// How long from the start (`30m`, `2h`, `1d`); or give --to.
    #[arg(long = "for", value_name = "SILENCE_FOR")]
    pub duration: Option<String>,
    /// Why; empty = none.
    #[arg(long, value_name = "COMMENT", default_value = "")]
    pub comment: String,
    /// Who puts it in; empty = the calling account.
    #[arg(long, value_name = "BY")]
    pub by: Option<String>,
    /// true = a DRY RUN: the silence checked and shown — nothing kept.
    #[arg(long = "dry-run", value_name = "DRY_RUN", num_args = 0..=1, default_missing_value = "true", action = clap::ArgAction::Set, default_value_t = false)]
    pub dry_run: bool,
    /// The form of the answer: text or json.
    #[arg(long = "output", value_name = "OUTPUT", default_value = "text", action = clap::ArgAction::Set, value_parser = crate::output_json())]
    pub json: bool,
}

/// `remove silence`'s parameters.
#[derive(clap::Args)]
pub struct RemoveSilence {
    /// The silence's id (`aoex ntfr list silences`).
    #[arg(long, value_name = "SILENCE_ID")]
    pub id: String,
    /// true = a DRY RUN: the silence shown — nothing removed.
    #[arg(long = "dry-run", value_name = "DRY_RUN", num_args = 0..=1, default_missing_value = "true", action = clap::ArgAction::Set, default_value_t = false)]
    pub dry_run: bool,
    /// The form of the answer: text or json.
    #[arg(long = "output", value_name = "OUTPUT", default_value = "text", action = clap::ArgAction::Set, value_parser = crate::output_json())]
    pub json: bool,
}

#[derive(Subcommand)]
pub enum DeliverCmd {
    /// Send every digest and group whose window is over, as one message each.
    ///
    /// A route with `digest` or `group_by` gathers its events in the
    /// notifier's state; this sends each gathering whose window is over as
    /// ONE message to the route's channels (how many events, the list, the
    /// highest severity) and forgets it — one whose every delivery failed is
    /// kept and tried again. It also tells what a route with `later = true`
    /// held back, once the silence, the window or the hours are over and the
    /// problem is still open. Run it on a schedule (every minute). Exit 1 when
    /// a digest could not be delivered.
    Digests {
        /// true = a DRY RUN: the digests due are shown — nothing sent, nothing forgotten.
        #[arg(long = "dry-run", value_name = "DRY_RUN", num_args = 0..=1, default_missing_value = "true", action = clap::ArgAction::Set, default_value_t = false)]
        dry_run: bool,
        /// The form of the answer: text or json.
        #[arg(long = "output", value_name = "OUTPUT", default_value = "text", action = clap::ArgAction::Set, value_parser = crate::output_json())]
        json: bool,
    },
}

fn rfc(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

/// The silence the parameters describe (its id empty).
pub fn silence_of(a: &AddSilence, by: String, now: DateTime<Utc>) -> Result<Silence, String> {
    let from = match a.from.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(f) => DateTime::parse_from_rfc3339(f).map_err(|e| format!("--from {f}: an RFC 3339 time ({e})"))?.with_timezone(&Utc),
        None => now,
    };
    let to = match (a.to.as_deref().map(str::trim).filter(|s| !s.is_empty()), a.duration.as_deref().map(str::trim).filter(|s| !s.is_empty())) {
        (Some(t), _) => t.to_string(),
        (None, Some(d)) => rfc(from + chrono::Duration::seconds(ntfr_lib::routes::duration_secs(d).map_err(|e| e.replace("throttle", "--for"))?)),
        (None, None) => return Err("--to or --for: when the silence ends".into()),
    };
    Ok(Silence { id: String::new(), events: a.events.clone(), matchers: a.matchers.clone(), from: rfc(from), to, by, at: rfc(now), comment: a.comment.clone() })
}

pub fn add(a: AddSilence, caller: impl FnOnce() -> String) -> Result<ExitCode, String> {
    let now = Utc::now();
    let by = a.by.clone().filter(|b| !b.trim().is_empty()).unwrap_or_else(caller);
    let s = silence_of(&a, by, now)?;
    let s = if a.dry_run {
        silence::check(&s, now)?;
        s
    } else {
        silence::add(&silence::path(), s, now)?
    };
    if a.json {
        println!("{}", json!({ "dry_run": a.dry_run, "silence": s }));
    } else {
        let what = [s.events.join(", "), s.matchers.join(", ")].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" where ");
        println!("{}{}: {} held back from {} to {}", if a.dry_run { "DRY RUN — would keep " } else { "" }, if s.id.is_empty() { "silence" } else { &s.id }, what, s.from, s.to);
    }
    Ok(ExitCode::SUCCESS)
}

pub fn remove(r: RemoveSilence) -> Result<ExitCode, String> {
    let p = silence::path();
    let s = if r.dry_run {
        silence::load(&p)?.into_iter().find(|s| s.id == r.id).ok_or_else(|| format!("--id {}: no such silence (`aoex ntfr list silences`)", r.id))?
    } else {
        silence::remove(&p, &r.id)?
    };
    if r.json {
        println!("{}", json!({ "dry_run": r.dry_run, "removed": s }));
    } else {
        println!("{}removed {}: {} no longer held back", if r.dry_run { "DRY RUN — would have " } else { "" }, s.id, [s.events.join(", "), s.matchers.join(", ")].join(" "));
    }
    Ok(ExitCode::SUCCESS)
}

pub fn list(all: bool, json: bool) -> Result<ExitCode, String> {
    let now = Utc::now();
    let rows: Vec<Silence> = silence::load(&silence::path())?.into_iter().filter(|s| all || s.state(now) != "ended").collect();
    if json {
        let v: Vec<_> = rows.iter().map(|s| json!({ "silence": s, "state": s.state(now) })).collect();
        println!("{}", json!({ "silences": v }));
    } else if rows.is_empty() {
        println!("no silences");
    } else {
        for s in &rows {
            println!("{:<7} {:<8} {} to {}  {:<24} {:<20} {:<10} {}", s.id, s.state(now), s.from, s.to, s.events.join(","), s.matchers.join(","), s.by, s.comment);
        }
    }
    Ok(ExitCode::SUCCESS)
}

pub fn deliver(path: &Path, cmd: DeliverCmd) -> Result<ExitCode, String> {
    let DeliverCmd::Digests { dry_run, json } = cmd;
    let cfg = crate::load(path)?;
    let mut cfg = cfg;
    cfg.address_of = Some(crate::people::address_of);
    let rows = ntfr_lib::digest::deliver_due(&cfg, &ntfr_lib::state::path(), Utc::now(), dry_run);
    let mut rows = rows;
    rows.extend(ntfr_lib::later::tell(&cfg, &ntfr_lib::state::path(), Utc::now(), dry_run, &|ev| ntfr_lib::routes::Effective::load(&cfg, &ev.source, ev.fields.get("family").map(String::as_str))));
    let failed = rows.iter().any(|r| !r.ok);
    if json {
        println!("{}", json!({ "dry_run": dry_run, "digests": rows, "ok": !failed }));
    } else if rows.is_empty() {
        println!("no digest is due{}", if dry_run { " (dry run)" } else { "" });
    } else {
        for r in &rows {
            println!("{:<32} {:>4} events  {:<24} {}  {}", r.key, r.events, r.channels.join(", "), if r.ok { "ok" } else { "FAILED" }, r.detail);
        }
    }
    Ok(if failed { ExitCode::from(1) } else { ExitCode::SUCCESS })
}

#[cfg(test)]
mod tests {
    use super::*;

    // tests: add silence
    #[test]
    fn a_silence_is_given_by_its_end_or_its_length() {
        let now = DateTime::parse_from_rfc3339("2026-12-23T10:00:00Z").unwrap().with_timezone(&Utc);
        let a = AddSilence { events: vec!["run.failed".into()], matchers: vec![], from: None, to: None, duration: Some("2h".into()), comment: String::new(), by: None, dry_run: true, json: false };
        let s = silence_of(&a, "alice".into(), now).unwrap();
        assert_eq!((s.from.as_str(), s.to.as_str()), ("2026-12-23T10:00:00Z", "2026-12-23T12:00:00Z"));
        let none = AddSilence { duration: None, ..a };
        assert!(silence_of(&none, "alice".into(), now).unwrap_err().contains("--to or --for"));
    }
}
