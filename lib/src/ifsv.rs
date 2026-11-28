//! An INCIDENT IN AO'S OWN ICT SERVICE MANAGEMENT (ICSV, stored by ifsv): a
//! trigger opens one — through `aoex-ifsv incident open` on this host or ifsv's REST API
//! with a service account's token — and the resolving event of the same
//! dedup key resolves it. The open incident's id is kept in the notifier's
//! state, so a repeated trigger opens no second incident: it UPDATES the
//! open one (a note in its journal, `incident note`).
//!
//! CORRELATED EVENTS OPEN ONE INCIDENT: events of one dedup key (moni sends
//! its correlated group's id, `moni.group:<id>`, as the key) are the
//! MEMBERS of one incident — each new member is a note, the incident is
//! resolved when the last member resolves.
//!
//! The incident comes in by the channel `alert`, with the channel's (or the
//! event's) category, so the desk routes it to its assignment group. An
//! event ifsv raised itself (`ifsv.*`) never opens an ifsv incident.
//!
//! Impact × urgency follow the severity: critical high × high · error high
//! × medium · warning medium × medium · info low × low.

use serde_json::{json, Value};

use crate::channels::{opt, timeout, Ifsv, Via};
use crate::http::{join, pct, Req};
use crate::state::Open;
use crate::{Action, Event, Severity, State};

fn impact_urgency(s: Severity) -> (&'static str, &'static str) {
    match s {
        Severity::Critical => ("high", "high"),
        Severity::Error => ("high", "medium"),
        Severity::Warning => ("medium", "medium"),
        Severity::Info => ("low", "low"),
    }
}

fn bin(s: &Ifsv) -> String {
    s.bin.clone().or_else(|| std::env::var("AO_IFSV_BIN").ok().filter(|b| !b.trim().is_empty())).unwrap_or_else(|| "aoex-ifsv".into())
}

fn title(ev: &Event) -> String {
    format!("[AO {}] {}", ev.name(), ev.title).replace(['\r', '\n'], " ")
}

fn note(ev: &Event) -> String {
    let mut n = format!("{} — resolved by {} ({})", ev.title, ev.name(), ev.dedup_key());
    if !ev.text.is_empty() {
        n.push_str(&format!(": {}", ev.text.replace(['\r', '\n'], " ")));
    }
    n
}

fn run_cli(s: &Ifsv, args: &[String]) -> Result<String, String> {
    let b = bin(s);
    let mut all: Vec<String> = args.to_vec();
    if let Some(st) = &s.store {
        all.push("--store".into());
        all.push(crate::expand(st));
    }
    let out = std::process::Command::new(&b).args(&all).stdin(std::process::Stdio::null()).output().map_err(|e| format!("{b}: {e}"))?;
    if !out.status.success() {
        let why = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(format!("{b} {}: {}", args.get(1).cloned().unwrap_or_default(), if why.is_empty() { format!("exit {}", out.status) } else { why }));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn open(s: &Ifsv, ev: &Event) -> Result<String, String> {
    let (impact, urgency) = impact_urgency(ev.severity);
    let ci = s.ci.clone().or_else(|| ev.fields.get("ci").cloned());
    let category = s.category.clone().or_else(|| ev.fields.get("category").cloned());
    let requester = Some(ev.source.clone()).filter(|x| !x.is_empty());
    match s.via {
        Via::Cli => {
            let mut a: Vec<String> =
                ["incident", "open", "--title", &title(ev), "--impact", impact, "--urgency", urgency, "--channel", "alert", "--output", "json"].iter().map(|x| x.to_string()).collect();
            for (flag, v) in [("--service", &s.service), ("--ci", &ci), ("--assignee", &s.assignee), ("--category", &category), ("--requester", &requester)] {
                if let Some(v) = v {
                    a.push(flag.into());
                    a.push(v.clone());
                }
            }
            let out = run_cli(s, &a)?;
            let v: Value = serde_json::from_str(out.trim()).map_err(|e| format!("ifsv incident open: not the JSON it promises ({e})"))?;
            v["id"].as_str().map(str::to_string).ok_or_else(|| "ifsv incident open: no id in the answer".into())
        }
        Via::Rest => {
            let url = join(&crate::resolve(s.url.as_deref().unwrap_or_default())?, "api/v1/ifsv/incidents");
            let token = opt(&s.token)?.ok_or("ifsv: via = \"rest\" needs `token`")?;
            let mut body = json!({ "title": title(ev), "impact": impact, "urgency": urgency, "channel": "alert", "source": ev.dedup_key() });
            for (k, v) in [("service", &s.service), ("ci", &ci), ("assignee", &s.assignee), ("category", &category), ("requester", &requester)] {
                if let Some(v) = v {
                    body[k] = json!(v);
                }
            }
            let a = Req::json("POST", &url, &body).limits(timeout(s.timeout_secs), Some(s.retries.unwrap_or(0))).header("Authorization", &format!("Bearer {token}")).send()?;
            let v: Value = serde_json::from_str(&a.body).map_err(|e| format!("ifsv: {e}"))?;
            v["id"].as_str().map(str::to_string).ok_or_else(|| "ifsv: no id in the answer".into())
        }
    }
}

fn resolve_incident(s: &Ifsv, id: &str, ev: &Event) -> Result<(), String> {
    match s.via {
        Via::Cli => run_cli(s, &["incident".into(), "resolve".into(), "--id".into(), id.into(), "--note".into(), note(ev)]).map(drop),
        Via::Rest => {
            let url = join(&crate::resolve(s.url.as_deref().unwrap_or_default())?, &format!("api/v1/ifsv/incidents/{}/resolve", pct(id)));
            let token = opt(&s.token)?.ok_or("ifsv: via = \"rest\" needs `token`")?;
            Req::json("POST", &url, &json!({ "note": note(ev) })).limits(timeout(s.timeout_secs), Some(s.retries.unwrap_or(0))).header("Authorization", &format!("Bearer {token}")).send().map(drop)
        }
    }
}

/// A note on the open incident (`incident note`): a repeat, a new member
/// of its group, a member resolved.
fn note_incident(s: &Ifsv, id: &str, text: &str) -> Result<(), String> {
    let text = text.replace(['\r', '\n'], " ");
    match s.via {
        Via::Cli => run_cli(s, &["incident".into(), "note".into(), "--id".into(), id.into(), "--note".into(), text]).map(drop),
        Via::Rest => {
            let url = join(&crate::resolve(s.url.as_deref().unwrap_or_default())?, &format!("api/v1/ifsv/incidents/{}/note", pct(id)));
            let token = opt(&s.token)?.ok_or("ifsv: via = \"rest\" needs `token`")?;
            Req::json("POST", &url, &json!({ "note": text })).limits(timeout(s.timeout_secs), Some(s.retries.unwrap_or(0))).header("Authorization", &format!("Bearer {token}")).send().map(drop)
        }
    }
}

/// What the event is about within its incident (`trigger/asset`, else the key).
fn member(ev: &Event) -> String {
    let m = ev.subject();
    if m.is_empty() {
        ev.dedup_key()
    } else {
        m
    }
}

pub(crate) fn send(s: &Ifsv, name: &str, ev: &Event, st: &mut State) -> Result<String, String> {
    // ifsv's own notices (ifsv.incident.opened …) never open an incident: a loop
    if ev.source == "ifsv" {
        return Ok("not sent: an ifsv event never opens an ifsv incident".into());
    }
    let key = ev.dedup_key();
    let who = member(ev);
    match ev.action {
        Action::Trigger => {
            if let Some(o) = st.open_of(name, &key).cloned() {
                let id = o.id.clone().unwrap_or_default();
                let mut o = o;
                let new = !o.members.contains(&who);
                let text = if new { format!("{} joins this incident ({}): {}", who, ev.name(), ev.title) } else { format!("again: {} ({})", ev.title, ev.name()) };
                note_incident(s, &id, &text)?;
                if new {
                    o.members.push(who);
                    st.set_open(name, &key, o.clone());
                }
                return Ok(format!("updated {id} for {key} ({} member(s))", o.members.len()));
            }
            let id = open(s, ev)?;
            st.set_open(name, &key, Open { severity: ev.severity, id: Some(id.clone()), at: chrono::Utc::now().timestamp(), members: vec![who], ..Default::default() });
            Ok(format!("opened {id}"))
        }
        Action::Resolve => match st.open_of(name, &key).cloned() {
            Some(mut o) if o.id.is_some() => {
                let id = o.id.clone().unwrap_or_default();
                o.members.retain(|m| m != &who);
                if !o.members.is_empty() {
                    note_incident(s, &id, &format!("{who} resolved ({}); {} member(s) still open: {}", ev.name(), o.members.len(), o.members.join(", ")))?;
                    let left = o.members.len();
                    st.set_open(name, &key, o);
                    return Ok(format!("{id}: {who} resolved, {left} member(s) still open"));
                }
                resolve_incident(s, &id, ev)?;
                st.close(name, &key);
                Ok(format!("resolved {id}"))
            }
            _ => Ok(format!("no open incident for {key}")),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::channels::{send_with, Channel};
    use crate::testkit::Mock;

    /// MAKE A FILE THIS TEST WROTE RUNNABLE, without "Text file busy": a file
    /// written by this process is, for a moment, open for writing in every child
    /// another test's thread forks just then (the descriptor is closed at that
    /// child's exec, not at its fork) — and running a file someone holds open for
    /// writing is ETXTBSY. So the file that is run is a fresh copy a child process
    /// (`install`) writes and this process only renames into place: no process of
    /// this test ever holds the executable open for writing.
    fn make_executable(path: impl AsRef<std::path::Path>) {
        let path = path.as_ref();
        let mut fresh = path.as_os_str().to_owned();
        fresh.push(".fresh");
        let st = std::process::Command::new("install").args(["-m", "755"]).arg(path).arg(&fresh).status().expect("run install");
        assert!(st.success(), "install {} failed", path.display());
        std::fs::rename(&fresh, path).unwrap();
    }

    fn ifsv_rest(url: String) -> Ifsv {
        Ifsv { via: Via::Rest, url: Some(url), token: Some("env:AO_NOTIFY_TEST_IFSV".into()), bin: None, store: None, service: Some("erp".into()), ci: None, assignee: Some("ops".into()), category: None, timeout_secs: Some(5), retries: None }
    }

    #[test]
    fn rest_opens_once_and_resolves_on_the_resolution() {
        let m = Mock::start(vec![(201, r#"{"id":"INC-7","status":"new"}"#.into()), (200, r#"{"id":"INC-7"}"#.into()), (200, r#"{"id":"INC-7","status":"resolved"}"#.into())]);
        std::env::set_var("AO_NOTIFY_TEST_IFSV", "sess-1");
        let c = Channel::Ifsv(ifsv_rest(m.base()));
        let mut st = State::default();
        let open_ev = Event::new("moni", "problem.opened", Severity::Critical, "disk full on h1").field("trigger", "disk").field("asset", "h1");
        assert_eq!(send_with(&c, "icsv", &open_ev, &mut st).unwrap(), "opened INC-7");
        let g = m.last();
        assert_eq!((g.path.as_str(), g.header("authorization")), ("/api/v1/ifsv/incidents", Some("Bearer sess-1")));
        let v = g.json();
        assert_eq!((v["impact"].as_str(), v["urgency"].as_str(), v["service"].as_str(), v["assignee"].as_str()), (Some("high"), Some("high"), Some("erp"), Some("ops")));
        assert_eq!(v["title"], "[AO moni.problem.opened] disk full on h1");
        assert_eq!(send_with(&c, "icsv", &open_ev, &mut st).unwrap(), "updated INC-7 for moni.problem:disk/h1 (1 member(s))");
        let g = m.last();
        assert_eq!(g.path, "/api/v1/ifsv/incidents/INC-7/note", "a repeat is a note, no second incident");
        assert_eq!(m.requests().iter().filter(|r| r.path == "/api/v1/ifsv/incidents").count(), 1);
        let done = Event::new("moni", "problem.resolved", Severity::Info, "disk full on h1 resolved").field("trigger", "disk").field("asset", "h1");
        assert_eq!(send_with(&c, "icsv", &done, &mut st).unwrap(), "resolved INC-7");
        let g = m.last();
        assert_eq!(g.path, "/api/v1/ifsv/incidents/INC-7/resolve");
        assert!(g.json()["note"].as_str().unwrap().contains("moni.problem.resolved"));
        assert!(st.open.is_empty());
    }

    #[test]
    fn the_cli_is_called_with_the_mapped_priority() {
        let d = tempfile::tempdir().unwrap();
        let log = d.path().join("argv");
        let bin = d.path().join("aoex-ifsv");
        std::fs::write(&bin, format!("#!/bin/sh\necho \"$@\" >> {}\ncase \"$2\" in open) echo '{{\"id\":\"INC-3\"}}';; resolve) echo ok;; esac\n", log.display())).unwrap();
        make_executable(&bin);
        let s = Ifsv { via: Via::Cli, url: None, token: None, bin: Some(bin.display().to_string()), store: Some("/tmp/x.redb".into()), service: None, ci: None, assignee: None, category: Some("batch".into()), timeout_secs: None, retries: None };
        let c = Channel::Ifsv(s);
        let mut st = State::default();
        let ev = Event::new("wfen", "run.failed", Severity::Error, "run r1 failed").field("run", "r1");
        assert_eq!(send_with(&c, "icsv", &ev, &mut st).unwrap(), "opened INC-3");
        let done = Event::new("wfen", "run.recovered", Severity::Info, "run r1 recovered").field("run", "r1");
        assert_eq!(send_with(&c, "icsv", &done, &mut st).unwrap(), "resolved INC-3");
        let argv = std::fs::read_to_string(&log).unwrap();
        let lines: Vec<&str> = argv.lines().collect();
        assert_eq!(lines[0], "incident open --title [AO wfen.run.failed] run r1 failed --impact high --urgency medium --channel alert --output json --category batch --requester wfen --store /tmp/x.redb");
        assert!(lines[1].starts_with("incident resolve --id INC-3 --note run r1 recovered — resolved by wfen.run.recovered"), "{}", lines[1]);
    }

    #[test]
    fn a_correlated_group_is_one_incident_resolved_by_its_last_member() {
        let d = tempfile::tempdir().unwrap();
        let log = d.path().join("argv");
        let bin = d.path().join("aoex-ifsv");
        std::fs::write(&bin, format!("#!/bin/sh\necho \"$@\" >> {}\ncase \"$2\" in open) echo '{{\"id\":\"INC-5\"}}';; *) echo ok;; esac\n", log.display())).unwrap();
        make_executable(&bin);
        let s = Ifsv { via: Via::Cli, url: None, token: None, bin: Some(bin.display().to_string()), store: None, service: None, ci: None, assignee: None, category: None, timeout_secs: None, retries: None };
        let c = Channel::Ifsv(s);
        let mut st = State::default();
        let ev = |kind: &str, asset: &str| Event::new("moni", kind, Severity::Critical, &format!("{asset} down")).field("trigger", "ping").field("asset", asset).field("group", "by-site:bonn@20261104T090000Z").dedup("moni.group:by-site:bonn@20261104T090000Z");
        assert_eq!(send_with(&c, "icsv", &ev("problem.opened", "sw1"), &mut st).unwrap(), "opened INC-5");
        assert_eq!(send_with(&c, "icsv", &ev("problem.opened", "srv1"), &mut st).unwrap(), "updated INC-5 for moni.group:by-site:bonn@20261104T090000Z (2 member(s))");
        assert_eq!(send_with(&c, "icsv", &ev("problem.resolved", "sw1"), &mut st).unwrap(), "INC-5: ping/sw1 resolved, 1 member(s) still open");
        assert_eq!(send_with(&c, "icsv", &ev("problem.resolved", "srv1"), &mut st).unwrap(), "resolved INC-5");
        let argv = std::fs::read_to_string(&log).unwrap();
        let verbs: Vec<&str> = argv.lines().map(|l| l.split(' ').nth(1).unwrap_or("")).collect();
        assert_eq!(verbs, ["open", "note", "note", "resolve"], "ONE incident for the group");
        assert!(argv.lines().nth(1).unwrap().contains("ping/srv1 joins this incident"));
        // ifsv's own notices never come back as incidents
        let own = Event::new("ifsv", "incident.opened", Severity::Critical, "INC-5 opened");
        assert!(send_with(&c, "icsv", &own, &mut st).unwrap().starts_with("not sent"));
        assert_eq!(std::fs::read_to_string(&log).unwrap().lines().count(), 4);
    }
}
