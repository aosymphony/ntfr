//! An INCIDENT IN AO'S OWN ICT SERVICE MANAGEMENT (ISVM, stored by isvf): a trigger opens one — through
//! `aoex-isvf incident open` on this host or isvf's REST API with a service
//! account's token — and the resolving event of the same dedup key resolves
//! it. The open incident's id is kept in the notifier's state, so a
//! repeated trigger opens no second incident.
//!
//! Impact × urgency follow the severity: critical high × high · error high
//! × medium · warning medium × medium · info low × low.

use serde_json::{json, Value};

use crate::channels::{opt, timeout, Isvf, Via};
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

fn bin(s: &Isvf) -> String {
    s.bin.clone().or_else(|| std::env::var("AO_ISVF_BIN").ok().filter(|b| !b.trim().is_empty())).unwrap_or_else(|| "aoex-isvf".into())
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

fn run_cli(s: &Isvf, args: &[String]) -> Result<String, String> {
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

fn open(s: &Isvf, ev: &Event) -> Result<String, String> {
    let (impact, urgency) = impact_urgency(ev.severity);
    let ci = s.ci.clone().or_else(|| ev.fields.get("ci").cloned());
    match s.via {
        Via::Cli => {
            let mut a: Vec<String> = ["incident", "open", "--title", &title(ev), "--impact", impact, "--urgency", urgency, "--output", "json"].iter().map(|x| x.to_string()).collect();
            for (flag, v) in [("--service", &s.service), ("--ci", &ci), ("--assignee", &s.assignee)] {
                if let Some(v) = v {
                    a.push(flag.into());
                    a.push(v.clone());
                }
            }
            let out = run_cli(s, &a)?;
            let v: Value = serde_json::from_str(out.trim()).map_err(|e| format!("isvf incident open: not the JSON it promises ({e})"))?;
            v["id"].as_str().map(str::to_string).ok_or_else(|| "isvf incident open: no id in the answer".into())
        }
        Via::Rest => {
            let url = join(&crate::resolve(s.url.as_deref().unwrap_or_default())?, "api/v1/isvf/incidents");
            let token = opt(&s.token)?.ok_or("isvf: via = \"rest\" needs `token`")?;
            let mut body = json!({ "title": title(ev), "impact": impact, "urgency": urgency });
            for (k, v) in [("service", &s.service), ("ci", &ci), ("assignee", &s.assignee)] {
                if let Some(v) = v {
                    body[k] = json!(v);
                }
            }
            let a = Req::json("POST", &url, &body).limits(timeout(s.timeout_secs), Some(s.retries.unwrap_or(0))).header("Authorization", &format!("Bearer {token}")).send()?;
            let v: Value = serde_json::from_str(&a.body).map_err(|e| format!("isvf: {e}"))?;
            v["id"].as_str().map(str::to_string).ok_or_else(|| "isvf: no id in the answer".into())
        }
    }
}

fn resolve_incident(s: &Isvf, id: &str, ev: &Event) -> Result<(), String> {
    match s.via {
        Via::Cli => run_cli(s, &["incident".into(), "resolve".into(), "--id".into(), id.into(), "--note".into(), note(ev)]).map(drop),
        Via::Rest => {
            let url = join(&crate::resolve(s.url.as_deref().unwrap_or_default())?, &format!("api/v1/isvf/incidents/{}/resolve", pct(id)));
            let token = opt(&s.token)?.ok_or("isvf: via = \"rest\" needs `token`")?;
            Req::json("POST", &url, &json!({ "note": note(ev) })).limits(timeout(s.timeout_secs), Some(s.retries.unwrap_or(0))).header("Authorization", &format!("Bearer {token}")).send().map(drop)
        }
    }
}

pub(crate) fn send(s: &Isvf, name: &str, ev: &Event, st: &mut State) -> Result<String, String> {
    let key = ev.dedup_key();
    match ev.action {
        Action::Trigger => {
            if let Some(o) = st.open_of(name, &key) {
                return Ok(format!("{} already open for {key}", o.id.clone().unwrap_or_default()));
            }
            let id = open(s, ev)?;
            st.set_open(name, &key, Open { severity: ev.severity, id: Some(id.clone()), at: chrono::Utc::now().timestamp() });
            Ok(format!("opened {id}"))
        }
        Action::Resolve => match st.open_of(name, &key).and_then(|o| o.id.clone()) {
            Some(id) => {
                resolve_incident(s, &id, ev)?;
                st.close(name, &key);
                Ok(format!("resolved {id}"))
            }
            None => Ok(format!("no open incident for {key}")),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::channels::{send_with, Channel};
    use crate::testkit::Mock;

    fn isvf_rest(url: String) -> Isvf {
        Isvf { via: Via::Rest, url: Some(url), token: Some("env:AO_NOTIFY_TEST_ISVF".into()), bin: None, store: None, service: Some("erp".into()), ci: None, assignee: Some("ops".into()), timeout_secs: Some(5), retries: None }
    }

    #[test]
    fn rest_opens_once_and_resolves_on_the_resolution() {
        let m = Mock::start(vec![(201, r#"{"id":"INC-7","status":"new"}"#.into()), (200, r#"{"id":"INC-7","status":"resolved"}"#.into())]);
        std::env::set_var("AO_NOTIFY_TEST_ISVF", "sess-1");
        let c = Channel::Isvf(isvf_rest(m.base()));
        let mut st = State::default();
        let open_ev = Event::new("moni", "problem.opened", Severity::Critical, "disk full on h1").field("trigger", "disk").field("asset", "h1");
        assert_eq!(send_with(&c, "isvm", &open_ev, &mut st).unwrap(), "opened INC-7");
        let g = m.last();
        assert_eq!((g.path.as_str(), g.header("authorization")), ("/api/v1/isvf/incidents", Some("Bearer sess-1")));
        let v = g.json();
        assert_eq!((v["impact"].as_str(), v["urgency"].as_str(), v["service"].as_str(), v["assignee"].as_str()), (Some("high"), Some("high"), Some("erp"), Some("ops")));
        assert_eq!(v["title"], "[AO moni.problem.opened] disk full on h1");
        assert_eq!(send_with(&c, "isvm", &open_ev, &mut st).unwrap(), "INC-7 already open for moni.problem:disk/h1");
        assert_eq!(m.requests().len(), 1, "no second incident");
        let done = Event::new("moni", "problem.resolved", Severity::Info, "disk full on h1 resolved").field("trigger", "disk").field("asset", "h1");
        assert_eq!(send_with(&c, "isvm", &done, &mut st).unwrap(), "resolved INC-7");
        let g = m.last();
        assert_eq!(g.path, "/api/v1/isvf/incidents/INC-7/resolve");
        assert!(g.json()["note"].as_str().unwrap().contains("moni.problem.resolved"));
        assert!(st.open.is_empty());
    }

    #[test]
    fn the_cli_is_called_with_the_mapped_priority() {
        let d = tempfile::tempdir().unwrap();
        let log = d.path().join("argv");
        let bin = d.path().join("aoex-isvf");
        std::fs::write(&bin, format!("#!/bin/sh\necho \"$@\" >> {}\ncase \"$2\" in open) echo '{{\"id\":\"INC-3\"}}';; resolve) echo ok;; esac\n", log.display())).unwrap();
        std::process::Command::new("chmod").arg("+x").arg(&bin).status().unwrap();
        let s = Isvf { via: Via::Cli, url: None, token: None, bin: Some(bin.display().to_string()), store: Some("/tmp/x.redb".into()), service: None, ci: None, assignee: None, timeout_secs: None, retries: None };
        let c = Channel::Isvf(s);
        let mut st = State::default();
        let ev = Event::new("wfen", "run.failed", Severity::Error, "run r1 failed").field("run", "r1");
        assert_eq!(send_with(&c, "isvm", &ev, &mut st).unwrap(), "opened INC-3");
        let done = Event::new("wfen", "run.recovered", Severity::Info, "run r1 recovered").field("run", "r1");
        assert_eq!(send_with(&c, "isvm", &done, &mut st).unwrap(), "resolved INC-3");
        let argv = std::fs::read_to_string(&log).unwrap();
        let lines: Vec<&str> = argv.lines().collect();
        assert_eq!(lines[0], "incident open --title [AO wfen.run.failed] run r1 failed --impact high --urgency medium --output json --store /tmp/x.redb");
        assert!(lines[1].starts_with("incident resolve --id INC-3 --note run r1 recovered — resolved by wfen.run.recovered"), "{}", lines[1]);
    }
}
