//! `add override`, `remove override`, `list overrides`: the stand-ins of the
//! on-call rotas kept by command ([`ntfr_lib::standins`]).

use std::path::Path;
use std::process::ExitCode;

use clap::Subcommand;
use ntfr_lib::standins::{self, Standin};
use serde_json::{json, Value};

#[derive(Subcommand)]
pub enum AddCmd {
    /// Put a stand-in into an on-call rota for a while.
    ///
    /// From OVERRIDE_FROM to OVERRIDE_TO (local times of the rota's time zone) MEMBER has the
    /// duty instead of the person whose turn it is; the newest override wins
    /// over older ones and over those written in the configuration. Kept
    /// beside the notifier's state, in force at once. Refused: a rota or a
    /// person the configuration does not have, a time that is over.
    Override {
        /// The rota (`aoex ntfr show on-call`).
        #[arg(long, value_name = "ROTA")]
        rota: String,
        /// Who takes the duty: a person of the configuration.
        #[arg(long, value_name = "MEMBER")]
        member: String,
        /// The start, local time of the rota: YYYY-MM-DDTHH:MM.
        #[arg(long, value_name = "OVERRIDE_FROM")]
        from: String,
        /// The end, local time of the rota: YYYY-MM-DDTHH:MM.
        #[arg(long, value_name = "OVERRIDE_TO")]
        to: String,
        /// Why; empty = none.
        #[arg(long, value_name = "COMMENT", default_value = "")]
        comment: String,
        /// Who puts it in; empty = the calling account.
        #[arg(long, value_name = "BY")]
        by: Option<String>,
        /// JSON instead of text.
        #[arg(long)]
        json: bool,
    },
    /// Hold back the events a silence matches for a while (every route, every family).
    ///
    /// From --from (default now) to --to (or for --for) no route sends an
    /// event the silence matches: its --event globs and every --match
    /// FIELD=GLOB. A resolution is never held back. Kept beside the
    /// notifier's state, in force at once; `aoex ntfr send` says
    /// `silenced by sil-<n>`. Refused: a time that is over, a silence that
    /// matches everything.
    Silence(crate::hush::AddSilence),
    /// Add a person's own contact rule: which channels, from which severity, after how long.
    ///
    /// With rules, a rota's escalation level tells the person through the
    /// rules whose --min-severity the event reaches: those without --after
    /// at once, the others by `aoex ntfr escalate notices` once --after has
    /// passed while nobody acknowledged. Kept beside the notifier's state
    /// (the person's rules of the file stay). Refused: a person or a
    /// channel the configuration does not have.
    #[command(name = "contact-rule")]
    ContactRule(crate::contact_cmd::AddRule),
    /// Give a person quiet hours: below --min-severity nothing reaches the person then.
    ///
    /// From --from to --to (local HH:MM of --timezone; over midnight when
    /// --to is before --from) an event below --min-severity (default
    /// critical) is not sent to the person; the route's own channels still
    /// get it. Kept beside the notifier's state, replacing the file's.
    #[command(name = "quiet-hours")]
    QuietHours(crate::contact_cmd::AddQuiet),
}

#[derive(Subcommand)]
pub enum RemoveCmd {
    /// Take a stand-in out of its rota: the turns are in force again.
    Override {
        /// The override's id (`aoex ntfr list overrides`).
        #[arg(long, value_name = "OVERRIDE_ID")]
        id: String,
        /// JSON instead of text.
        #[arg(long)]
        json: bool,
    },
    /// Take a silence out: the events it held back are sent again.
    Silence(crate::hush::RemoveSilence),
    /// Take a person's kept contact rule out.
    #[command(name = "contact-rule")]
    ContactRule(crate::contact_cmd::RemoveRule),
    /// End a person's kept quiet hours.
    #[command(name = "quiet-hours")]
    QuietHours(crate::contact_cmd::RemoveQuiet),
}

pub fn add(path: &Path, cmd: AddCmd, caller: impl FnOnce() -> String) -> Result<ExitCode, String> {
    let (rota, member, from, to, comment, by, json) = match cmd {
        AddCmd::Override { rota, member, from, to, comment, by, json } => (rota, member, from, to, comment, by, json),
        AddCmd::Silence(a) => return crate::hush::add(a, caller),
        AddCmd::ContactRule(a) => return crate::contact_cmd::add_rule(path, a, caller),
        AddCmd::QuietHours(a) => return crate::contact_cmd::add_quiet(path, a),
    };
    let cfg = crate::load(path)?;
    let by = by.filter(|b| !b.trim().is_empty()).unwrap_or_else(caller);
    let s = standins::add(&cfg, &standins::path(), Standin { id: String::new(), rota, member, from, to, by, at: ntfr_lib::now_rfc3339(), comment }, chrono::Utc::now())?;
    if json {
        println!("{}", json!(s));
    } else {
        println!("{}: {} has the duty of {} from {} to {}", s.id, s.member, s.rota, s.from, s.to);
    }
    Ok(ExitCode::SUCCESS)
}

pub fn remove(cmd: RemoveCmd) -> Result<ExitCode, String> {
    let (id, json) = match cmd {
        RemoveCmd::Override { id, json } => (id, json),
        RemoveCmd::Silence(r) => return crate::hush::remove(r),
        RemoveCmd::ContactRule(r) => return crate::contact_cmd::remove_rule(r),
        RemoveCmd::QuietHours(r) => return crate::contact_cmd::remove_quiet(r),
    };
    let s = standins::remove(&standins::path(), &id)?;
    if json {
        println!("{}", json!({ "removed": s }));
    } else {
        println!("removed {}: {} no longer stands in for {} ({} to {})", s.id, s.member, s.rota, s.from, s.to);
    }
    Ok(ExitCode::SUCCESS)
}

/// The kept ones (with their id), then those of the configuration file.
fn rows(cfg: &ntfr_lib::Config, kept: &[Standin], rota: Option<&str>) -> Vec<Value> {
    let mut out: Vec<Value> = kept.iter().map(|s| json!(s)).collect();
    for (name, r) in &cfg.rota {
        for o in r.overrides.iter().filter(|o| !kept.iter().any(|s| (&s.rota, &s.member, &s.from, &s.to) == (name, &o.member, &o.from, &o.to))) {
            out.push(json!({ "id": null, "rota": name, "member": o.member, "from": o.from, "to": o.to, "by": null, "comment": "in the configuration" }));
        }
    }
    out.retain(|r| rota.is_none_or(|x| r["rota"] == x));
    out
}

pub fn list(path: &Path, rota: Option<&str>, json: bool) -> Result<ExitCode, String> {
    let cfg = crate::load(path)?;
    let rows = rows(&cfg, &standins::load(&standins::path())?, rota);
    if json {
        println!("{}", json!({ "overrides": rows }));
    } else if rows.is_empty() {
        println!("no overrides");
    } else {
        let s = |r: &Value, k: &str| r[k].as_str().filter(|x| !x.is_empty()).unwrap_or("—").to_string();
        for r in &rows {
            println!("{:<8} {:<12} {:<12} {} to {}  {:<10} {}", s(r, "id"), s(r, "rota"), s(r, "member"), s(r, "from"), s(r, "to"), s(r, "by"), s(r, "comment"));
        }
    }
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::*;

    // tests: list overrides
    #[test]
    fn the_list_names_the_kept_ones_by_id_and_those_of_the_file_once() {
        let mut cfg = ntfr_lib::Config::parse_unchecked("[person.bob]\n[rota.ops]\ntimezone = \"UTC\"\nmembers = [\"bob\"]\nstart = \"2026-12-07\"\n[[rota.ops.override]]\nmember = \"bob\"\nfrom = \"2026-12-24T00:00\"\nto = \"2026-12-27T00:00\"\n").unwrap();
        let k = Standin { id: "ovr-3".into(), rota: "ops".into(), member: "bob".into(), from: "2026-12-28T00:00".into(), to: "2026-12-29T00:00".into(), by: "alice".into(), at: String::new(), comment: String::new() };
        // as read: the kept one stands before the file's
        cfg.rota.get_mut("ops").unwrap().overrides.insert(0, ntfr_lib::rota::Override { member: "bob".into(), from: k.from.clone(), to: k.to.clone() });
        let got = rows(&cfg, std::slice::from_ref(&k), None);
        assert_eq!(got.iter().map(|r| (r["id"].as_str(), r["from"].as_str().unwrap())).collect::<Vec<_>>(), [(Some("ovr-3"), "2026-12-28T00:00"), (None, "2026-12-24T00:00")]);
        assert!(rows(&cfg, &[k], Some("net")).is_empty());
    }
}
