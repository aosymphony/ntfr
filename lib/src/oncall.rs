//! The on-call destinations, each with RESOLVE semantics: PagerDuty
//! (Events API v2 trigger / resolve by dedup key), Opsgenie and Jira
//! Service Management (alert create / close by alias), Splunk On-Call
//! (VictorOps; the REST endpoint integration, RECOVERY by entity id),
//! Prometheus Alertmanager (POST /api/v2/alerts; a resolution sends
//! `endsAt`).

use serde_json::{json, Value};

use crate::channels::{opt, timeout, Alertmanager, OpsFlavor, Opsgenie, Pagerduty, SplunkOncall, PAGERDUTY_URL, SPLUNK_ONCALL_URL};
use crate::http::{join, pct, Req};
use crate::state::Open;
use crate::{resolve, Action, Event, Severity, State};

// ── PagerDuty ──────────────────────────────────────────────────────────

/// The Events API v2 body: a `trigger` with the event's facts as custom
/// details, or a `resolve` of the same dedup key.
pub fn pagerduty_payload(routing_key: &str, ev: &Event) -> Value {
    if ev.action == Action::Resolve {
        return json!({ "routing_key": routing_key, "event_action": "resolve", "dedup_key": ev.dedup_key() });
    }
    let mut v = json!({
        "routing_key": routing_key,
        "event_action": "trigger",
        "dedup_key": ev.dedup_key(),
        "payload": {
            "summary": ev.title.chars().take(1024).collect::<String>(), "source": ev.host, "severity": ev.severity.word(), "component": ev.source,
            "class": ev.kind, "timestamp": ev.at, "custom_details": { "text": ev.text, "fields": ev.fields, "event": ev.name() },
        },
    });
    if let Some(l) = &ev.link {
        v["links"] = json!([{ "href": l, "text": "AO" }]);
    }
    v
}

pub(crate) fn pagerduty(p: &Pagerduty, ev: &Event) -> Result<String, String> {
    let key = resolve(&p.routing_key)?;
    let url = resolve(p.url.as_deref().unwrap_or(PAGERDUTY_URL))?;
    let a = Req::json("POST", &url, &pagerduty_payload(&key, ev)).limits(timeout(p.timeout_secs), p.retries).keyed().send()?;
    Ok(format!("http {} {} {}", a.status, if ev.action == Action::Resolve { "resolved" } else { "triggered" }, ev.dedup_key()))
}

// ── Opsgenie / JSM ─────────────────────────────────────────────────────

pub const OPSGENIE_URL: &str = "https://api.opsgenie.com";
pub const JSM_URL: &str = "https://api.atlassian.com/jsm/ops/integration";

pub(crate) fn opsgenie_base(o: &Opsgenie) -> String {
    o.url.clone().unwrap_or_else(|| if o.flavor == OpsFlavor::Jsm { JSM_URL.into() } else { OPSGENIE_URL.into() })
}

/// P1 critical · P2 error · P3 warning · P5 info
pub fn opsgenie_priority(s: Severity) -> &'static str {
    match s {
        Severity::Critical => "P1",
        Severity::Error => "P2",
        Severity::Warning => "P3",
        Severity::Info => "P5",
    }
}

/// The create body (alias = the dedup key, so a repeat is one alert).
pub fn opsgenie_payload(o: &Opsgenie, ev: &Event) -> Value {
    let mut v = json!({
        "message": ev.title.chars().take(130).collect::<String>(),
        "alias": ev.dedup_key().chars().take(512).collect::<String>(),
        "description": ev.body().to_string().chars().take(15000).collect::<String>(),
        "details": ev.fields,
        "entity": ev.subject(),
        "source": ev.host,
        "priority": opsgenie_priority(ev.severity),
        "tags": o.tags.iter().cloned().chain([ev.source.clone(), ev.name()]).collect::<Vec<_>>(),
    });
    if !o.teams.is_empty() {
        v["responders"] = json!(o.teams.iter().map(|t| json!({ "type": "team", "name": t })).collect::<Vec<_>>());
    }
    v
}

pub(crate) fn opsgenie(o: &Opsgenie, ev: &Event) -> Result<String, String> {
    let key = resolve(&o.api_key)?;
    let base = resolve(&opsgenie_base(o))?;
    let auth = format!("GenieKey {key}");
    let t = timeout(o.timeout_secs);
    let (url, body, did) = if ev.action == Action::Resolve {
        (join(&base, &format!("v2/alerts/{}/close?identifierType=alias", pct(&ev.dedup_key()))), json!({ "source": ev.host, "note": ev.title }), "closed")
    } else {
        (join(&base, "v2/alerts"), opsgenie_payload(o, ev), "created")
    };
    let a = Req::json("POST", &url, &body).limits(t, o.retries).keyed().header("Authorization", &auth).send()?;
    let req: Value = serde_json::from_str(&a.body).unwrap_or_default();
    Ok(format!("http {} {did} {} {}", a.status, ev.dedup_key(), req["requestId"].as_str().unwrap_or_default()).trim().to_string())
}

// ── Splunk On-Call (VictorOps) ─────────────────────────────────────────

/// CRITICAL critical and error · WARNING warning · INFO info · RECOVERY a
/// resolution
pub fn splunk_oncall_type(ev: &Event) -> &'static str {
    match (ev.action, ev.severity) {
        (Action::Resolve, _) => "RECOVERY",
        (_, Severity::Critical | Severity::Error) => "CRITICAL",
        (_, Severity::Warning) => "WARNING",
        (_, Severity::Info) => "INFO",
    }
}

/// The REST endpoint body: `entity_id` = the dedup key (one incident; its
/// RECOVERY resolves it), the title, the body as state message, the
/// fields as extra keys.
pub fn splunk_oncall_payload(ev: &Event) -> Value {
    let mut v = json!({
        "message_type": splunk_oncall_type(ev),
        "entity_id": ev.dedup_key(),
        "entity_display_name": ev.title.chars().take(512).collect::<String>(),
        "state_message": ev.body(),
        "host_name": ev.host,
        "monitoring_tool": "AO",
        "ao_event": ev.name(),
        "ao_family": ev.source,
        "ao_severity": ev.severity.word(),
    });
    if let Ok(t) = chrono::DateTime::parse_from_rfc3339(&ev.at) {
        v["state_start_time"] = json!(t.timestamp());
    }
    if let Some(l) = &ev.link {
        v["alert_url"] = json!(l);
    }
    for (k, x) in &ev.fields {
        let key = format!("ao_field_{k}");
        if v.get(&key).is_none() {
            v[key] = json!(x);
        }
    }
    v
}

pub(crate) fn splunk_oncall(o: &SplunkOncall, ev: &Event) -> Result<String, String> {
    let key = resolve(&o.api_key)?;
    let base = resolve(o.url.as_deref().unwrap_or(SPLUNK_ONCALL_URL))?;
    let url = join(&base, &format!("{}/{}", pct(&key), pct(&o.routing_key)));
    // the API key is part of the URL: never in a message
    let hide = |e: String| if key.is_empty() { e } else { e.replace(&key, "<api_key>").replace(&pct(&key), "<api_key>") };
    let a = Req::json("POST", &url, &splunk_oncall_payload(ev)).limits(timeout(o.timeout_secs), o.retries).keyed().send().map_err(hide)?;
    Ok(format!("http {} {} {}", a.status, if ev.action == Action::Resolve { "recovered" } else { "triggered" }, ev.dedup_key()))
}

// ── Alertmanager ───────────────────────────────────────────────────────

/// One alert: labels identify it (the same for its resolution — the
/// severity it opened with is kept in the state), annotations describe it.
pub fn alertmanager_payload(a: &Alertmanager, ev: &Event, opened: Option<Severity>, now: chrono::DateTime<chrono::Utc>) -> Value {
    let sev = opened.unwrap_or(ev.severity);
    let mut labels = serde_json::Map::new();
    labels.insert("alertname".into(), json!(format!("{}.{}", ev.source, ev.stem())));
    labels.insert("family".into(), json!(ev.source));
    labels.insert("severity".into(), json!(sev.word()));
    labels.insert("dedup_key".into(), json!(ev.dedup_key()));
    labels.insert("instance".into(), json!(ev.host));
    // the raiser's identifying fields (never one of the labels above) stand
    // for the subject: a run id there would tell a trigger from its
    // resolution in another run
    let own = ev.label_pairs();
    let subject = ev.subject();
    if !subject.is_empty() && own.is_empty() {
        labels.insert("subject".into(), json!(subject));
    }
    for (k, v) in own {
        if !labels.contains_key(&k) {
            labels.insert(k, json!(v));
        }
    }
    for (k, v) in &a.labels {
        labels.insert(k.clone(), json!(v));
    }
    let ends = match ev.action {
        Action::Resolve => now,
        Action::Trigger => now + chrono::Duration::hours(a.active_hours.unwrap_or(24) as i64),
    };
    let mut alert = json!({
        "labels": labels,
        "annotations": { "summary": ev.title, "description": ev.text, "event": ev.name(), "fields": serde_json::to_string(&ev.fields).unwrap_or_default() },
        "endsAt": ends.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
    });
    if ev.action == Action::Trigger {
        alert["startsAt"] = json!(now.to_rfc3339_opts(chrono::SecondsFormat::Secs, true));
    }
    if let Some(l) = &ev.link {
        alert["generatorURL"] = json!(l);
    }
    json!([alert])
}

pub(crate) fn alertmanager(a: &Alertmanager, ev: &Event, st: &mut State) -> Result<String, String> {
    let base = resolve(&a.url)?;
    let name = format!("alertmanager:{}", a.url);
    let key = ev.dedup_key();
    let now = chrono::Utc::now();
    let opened = st.open_of(&name, &key).map(|o| o.severity);
    let body = alertmanager_payload(a, ev, if ev.action == Action::Resolve { opened } else { None }, now);
    let am_url = join(&base, "api/v2/alerts");
    let mut r = Req::json("POST", &am_url, &body).limits(timeout(a.timeout_secs), a.retries).keyed();
    if let Some(t) = opt(&a.token)? {
        r = r.header("Authorization", &format!("Bearer {t}"));
    } else if let Some(u) = &a.username {
        r = r.basic(u, &opt(&a.password)?.unwrap_or_default());
    }
    let got = r.send()?;
    match ev.action {
        Action::Trigger => st.set_open(&name, &key, Open { severity: ev.severity, id: None, at: now.timestamp(), members: Some(ev.subject()).filter(|s| !s.is_empty()).into_iter().collect(), ..Default::default() }),
        Action::Resolve => {
            st.close(&name, &key);
        }
    }
    Ok(format!("http {} {} {key}", got.status, if ev.action == Action::Resolve { "resolved" } else { "firing" }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::channels::{send, send_with, Channel};
    use crate::testkit::Mock;
    use std::collections::BTreeMap;

    fn ev() -> Event {
        Event::new("wfen", "run.failed", Severity::Error, "run r1 failed").text("step b exited 3").field("run", "r1").field("card", "nightly")
    }

    #[test]
    fn pagerduty_triggers_and_resolves_by_the_dedup_key() {
        let m = Mock::start(vec![(202, r#"{"status":"success"}"#.into())]);
        std::env::set_var("AO_NOTIFY_TEST_PD", "R0UT");
        let c = Channel::Pagerduty(Pagerduty { routing_key: "env:AO_NOTIFY_TEST_PD".into(), url: Some(m.url("/v2/enqueue")), api_token: None, api_url: None, timeout_secs: Some(5), retries: None });
        assert_eq!(send(&c, &ev()).unwrap(), "http 202 triggered wfen.run:r1");
        let v = m.last().json();
        assert_eq!((v["routing_key"].as_str(), v["event_action"].as_str(), v["payload"]["severity"].as_str()), (Some("R0UT"), Some("trigger"), Some("error")));
        assert_eq!(v["payload"]["component"], "wfen");
        send(&c, &ev().action(Action::Resolve)).unwrap();
        let v = m.last().json();
        assert_eq!((v["event_action"].as_str(), v["dedup_key"].as_str()), (Some("resolve"), Some("wfen.run:r1")));
        assert!(v.get("payload").is_none());
        let e = crate::Config::parse("[channel.p]\nkind = \"pagerduty\"\nrouting_key = \"R0UT1NG\"\n").unwrap_err();
        assert!(e.contains("routing_key is a secret"), "{e}");
    }

    #[test]
    fn opsgenie_creates_and_closes_by_alias_with_a_genie_key() {
        let m = Mock::start(vec![(202, r#"{"result":"Request will be processed","requestId":"q1"}"#.into())]);
        std::env::set_var("AO_NOTIFY_TEST_OG", "k-1");
        let o = Opsgenie { api_key: "env:AO_NOTIFY_TEST_OG".into(), flavor: OpsFlavor::Opsgenie, url: Some(m.base()), cloud_id: None, api_user: None, api_token: None, api_url: None, teams: vec!["ops".into()], tags: vec!["ao".into()], timeout_secs: Some(5), retries: None };
        let c = Channel::Opsgenie(o.clone());
        assert_eq!(send(&c, &ev()).unwrap(), "http 202 created wfen.run:r1 q1");
        let g = m.last();
        assert_eq!((g.path.as_str(), g.header("authorization")), ("/v2/alerts", Some("GenieKey k-1")));
        let v = g.json();
        assert_eq!((v["alias"].as_str(), v["priority"].as_str(), v["entity"].as_str()), (Some("wfen.run:r1"), Some("P2"), Some("r1")));
        assert_eq!(v["responders"][0], json!({"type": "team", "name": "ops"}));
        send(&c, &ev().action(Action::Resolve)).unwrap();
        assert_eq!(m.last().path, "/v2/alerts/wfen.run%3Ar1/close?identifierType=alias");
        let jsm = Opsgenie { flavor: OpsFlavor::Jsm, url: None, ..o };
        assert_eq!(opsgenie_base(&jsm), JSM_URL);
    }

    #[test]
    fn alertmanager_fires_and_resolves_with_the_same_labels() {
        let m = Mock::ok();
        let a = Alertmanager { url: m.base(), token: None, username: None, password: None, labels: BTreeMap::from([("team".into(), "ops".into())]), active_hours: None, timeout_secs: Some(5), retries: None };
        let c = Channel::Alertmanager(a);
        let mut st = State::default();
        assert!(send_with(&c, "am", &ev(), &mut st).unwrap().starts_with("http 200 firing"));
        let fire = m.last();
        assert_eq!(fire.path, "/api/v2/alerts");
        let f = fire.json();
        assert_eq!(f[0]["labels"]["alertname"], "wfen.run");
        assert_eq!(f[0]["labels"]["team"], "ops");
        assert!(f[0]["startsAt"].is_string());
        // the resolution comes as info; the alert's labels keep the opening severity
        let mut done = Event::new("wfen", "run.recovered", Severity::Info, "run r1 recovered").field("run", "r1");
        done.at = ev().at;
        send_with(&c, "am", &done, &mut st).unwrap();
        let r = m.last().json();
        assert_eq!(r[0]["labels"], f[0]["labels"], "the same alert");
        assert!(r[0].get("startsAt").is_none());
        assert!(st.open.is_empty());
    }

    #[test]
    fn label_fields_become_alert_labels_and_stay_the_same_on_the_resolution() {
        let m = Mock::ok();
        let a = Alertmanager { url: m.base(), token: None, username: None, password: None, labels: BTreeMap::new(), active_hours: None, timeout_secs: Some(5), retries: None };
        let c = Channel::Alertmanager(a);
        let mut st = State::default();
        let fail = Event::new("migr", "job.failed", Severity::Critical, "x")
            .label("job", "fs:file:///a->file:///b")
            .label("phase", "initial")
            .label("severity", "not-this")
            .field("run", "r1")
            .field("value", "3")
            .dedup("migr.job:fs:file:///a->file:///b:initial");
        send_with(&c, "am", &fail, &mut st).unwrap();
        let f = m.last().json();
        assert_eq!((f[0]["labels"]["job"].as_str(), f[0]["labels"]["phase"].as_str()), (Some("fs:file:///a->file:///b"), Some("initial")));
        assert_eq!((f[0]["labels"]["family"].as_str(), f[0]["labels"]["severity"].as_str()), (Some("migr"), Some("critical")), "a reserved label is not replaced");
        assert!(["value", "run", "subject"].iter().all(|k| f[0]["labels"].get(k).is_none()), "a measured value and a run id are annotations");
        let ok = Event::new("migr", "job.succeeded", Severity::Info, "y")
            .label("job", "fs:file:///a->file:///b")
            .label("phase", "initial")
            .field("run", "r2")
            .action(Action::Resolve)
            .dedup("migr.job:fs:file:///a->file:///b:initial");
        send_with(&c, "am", &ok, &mut st).unwrap();
        let r = m.last().json();
        assert_eq!(r[0]["labels"], f[0]["labels"], "the same alert");
        assert!(st.open.is_empty());
    }

    #[test]
    fn splunk_oncall_triggers_and_recovers_by_the_entity_id() {
        let m = Mock::start(vec![(200, r#"{"result":"success","entity_id":"wfen.run:r1"}"#.into())]);
        std::env::set_var("AO_NOTIFY_TEST_VO", "vo-key-1");
        let o = SplunkOncall { api_key: "env:AO_NOTIFY_TEST_VO".into(), routing_key: "ops".into(), url: Some(m.url("/integrations/generic/20131114/alert")), api_id: None, api_token: None, api_url: None, timeout_secs: Some(5), retries: Some(0) };
        let c = Channel::SplunkOncall(o.clone());
        assert!(c.resolves());
        assert_eq!(send(&c, &ev()).unwrap(), "http 200 triggered wfen.run:r1");
        let g = m.last();
        assert_eq!(g.path, "/integrations/generic/20131114/alert/vo-key-1/ops");
        let v = g.json();
        assert_eq!((v["message_type"].as_str(), v["entity_id"].as_str(), v["entity_display_name"].as_str()), (Some("CRITICAL"), Some("wfen.run:r1"), Some("run r1 failed")));
        assert_eq!((v["ao_field_run"].as_str(), v["monitoring_tool"].as_str()), (Some("r1"), Some("AO")));
        assert!(v["state_message"].as_str().unwrap().starts_with("step b exited 3"));
        assert_eq!(send(&c, &ev().action(Action::Resolve)).unwrap(), "http 200 recovered wfen.run:r1");
        assert_eq!(m.last().json()["message_type"], "RECOVERY");
        assert_eq!(splunk_oncall_type(&Event::new("ao", "x", Severity::Warning, "w")), "WARNING");
        let bad = Mock::start(vec![(400, "bad".into())]);
        let e = send(&Channel::SplunkOncall(SplunkOncall { url: Some(bad.base()), ..o }), &ev()).unwrap_err();
        assert!(!e.contains("vo-key-1"), "{e}");
        let e = crate::Config::parse("[channel.v]\nkind = \"victorops\"\napi_key = \"plain\"\nrouting_key = \"ops\"\n").unwrap_err();
        assert!(e.contains("api_key is a secret"), "{e}");
    }
}
