//! TWO-WAY ACKNOWLEDGEMENT (gap N25): what a person did with an alert in
//! the on-call tool, read back — `aoex ntfr sync acknowledgements`.
//!
//! For every alert the state holds open in a PagerDuty, Opsgenie, Splunk
//! On-Call or Alertmanager channel the far end is asked how it stands
//! (Splunk On-Call: [`crate::splunkback`]):
//!
//! - PagerDuty — REST API v2 "List incidents", `GET /incidents?incident_key=<dedup key>&date_range=all`
//!   with `Authorization: Token token=<api_token>` and `Accept: application/vnd.pagerduty+json;version=2`;
//!   `incidents[].status` triggered | acknowledged | resolved, the acknowledger from
//!   `acknowledgements[].acknowledger.summary`
//!   (source: developer.pagerduty.com/api-reference, "List incidents", parameters `incident_key`, `date_range`).
//! - Opsgenie — Alert API "Get alert", `GET /v2/alerts/<alias>?identifierType=alias` with
//!   `Authorization: GenieKey <api_key>`; `data.acknowledged`, `data.status` open | closed,
//!   `data.report.acknowledgedBy` (source: docs.opsgenie.com/docs/alert-api, "Get Alert").
//! - Jira Service Management (`flavor = "jsm"`) — JSM Operations REST API "Get alert by
//!   alias", `GET https://api.atlassian.com/jsm/ops/api/<cloudId>/v1/alerts/alias?alias=<alias>`
//!   with basic auth (Atlassian account email : API token; OAuth scope
//!   `read:ops-alert:jira-service-management`); `status` open | acked | resolved | snoozed |
//!   closed, `acknowledged`, `owner` (display name of the alert's owner — who took it)
//!   (source: developer.atlassian.com/cloud/jira/service-desk-ops/rest/v2/api-group-alerts,
//!   OpenAPI swagger.v3.json, path `/api/{cloudId}/v1/alerts/alias`, schema `AlertResponse`).
//!   The integration key (`api_key`) cannot read: the way back needs `cloud_id`, `api_user`
//!   and `api_token`.
//! - Alertmanager — API v2 (api/v2/openapi.yaml of prometheus/alertmanager): `GET
//!   /api/v2/alerts?filter=dedup_key="<key>"`; an alert whose `status.silencedBy` names a silence
//!   is ACKNOWLEDGED (a silence is Alertmanager's acknowledgement), by the silence's `createdBy`
//!   with its `comment` (`GET /api/v2/silence/<id>`); an alert no longer listed is gone.
//!
//! What came back is kept on the alert (`remote_state`) and shown on the
//! notification: an acknowledged alert acknowledges the open notices of its
//! dedup key (their escalation stops) and — once — the AO problems it
//! stands for (`aoex moni acknowledge problem`, the comment naming the tool
//! and the person). An alert RESOLVED there leaves — once — a note on those
//! problems (`aoex moni add note`): moni's own check ends them. Only reads
//! from the far end.

use serde::Serialize;
use serde_json::Value;

use crate::channels::{opt, timeout, Alertmanager, Channel, OpsFlavor, Opsgenie, Pagerduty, JSM_API_URL, PAGERDUTY_API_URL};
use crate::desk::Acknowledger;
use crate::http::{join, pct, Req};
use crate::{resolve, Config, State};

/// How an alert stands at the far end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remote {
    /// triggered | acknowledged | resolved | gone
    pub state: String,
    /// who acknowledged (or resolved) it there
    pub by: Option<String>,
    pub comment: Option<String>,
    /// the far end's id (a PagerDuty incident, an Opsgenie alert, a silence)
    pub id: Option<String>,
}

/// One line of `sync acknowledgements`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AckRow {
    pub channel: String,
    pub kind: String,
    pub key: String,
    pub state: Option<String>,
    pub by: Option<String>,
    /// none · acknowledged · would acknowledge · not read · error
    pub action: String,
    pub detail: String,
}

fn get(url: &str, t: std::time::Duration, retries: Option<u32>) -> Req<'_> {
    Req { method: "GET", url, headers: vec![("Accept".into(), "application/json".into())], body: Vec::new(), content_type: "application/json", timeout: t, retries: retries.unwrap_or(crate::http::RETRIES), keyed: false }
}

/// THE incident of a key among all it ever had: the open one, else the one
/// created last. (The key comes back with every new trouble of the cause.)
fn latest(list: &[Value]) -> Option<&Value> {
    list.iter().max_by_key(|i| (i["status"].as_str() != Some("resolved"), i["created_at"].as_str().unwrap_or_default().to_string()))
}

/// PagerDuty: the incident of the dedup key.
pub fn pagerduty(p: &Pagerduty, key: &str) -> Result<Remote, String> {
    let token = opt(&p.api_token)?.ok_or("no api_token (a REST API key with read access, by reference) — nothing to read back with")?;
    let base = resolve(p.api_url.as_deref().unwrap_or(PAGERDUTY_API_URL))?;
    let url = join(&base, &format!("incidents?incident_key={}&date_range=all&limit=100", pct(key)));
    let mut r = get(&url, timeout(p.timeout_secs), p.retries);
    r.headers = vec![("Accept".into(), "application/vnd.pagerduty+json;version=2".into()), ("Authorization".into(), format!("Token token={token}"))];
    let a = r.send()?;
    let v: Value = serde_json::from_str(&a.body).map_err(|e| format!("pagerduty: not JSON ({e})"))?;
    let Some(inc) = v["incidents"].as_array().and_then(|l| latest(l)) else {
        return Ok(Remote { state: "gone".into(), by: None, comment: None, id: None });
    };
    let state = inc["status"].as_str().unwrap_or("triggered").to_string();
    let by = inc["acknowledgements"].as_array().and_then(|l| l.last()).and_then(|a| a["acknowledger"]["summary"].as_str()).map(str::to_string).or_else(|| (state == "resolved").then(|| inc["last_status_change_by"]["summary"].as_str().map(str::to_string)).flatten());
    Ok(Remote { state, by, comment: None, id: inc["id"].as_str().map(str::to_string) })
}

/// Opsgenie: the alert of the alias (= the dedup key).
pub fn opsgenie(o: &Opsgenie, key: &str) -> Result<Remote, String> {
    if o.flavor == OpsFlavor::Jsm {
        return jsm(o, key);
    }
    let api = resolve(&o.api_key)?;
    let base = resolve(&crate::oncall::opsgenie_base(o))?;
    let url = join(&base, &format!("v2/alerts/{}?identifierType=alias", pct(key)));
    let mut r = get(&url, timeout(o.timeout_secs), o.retries);
    r.headers.push(("Authorization".into(), format!("GenieKey {api}")));
    let a = match r.send() {
        Ok(a) => a,
        Err(e) if e.starts_with("http 404") => return Ok(Remote { state: "gone".into(), by: None, comment: None, id: None }),
        Err(e) => return Err(e),
    };
    let v: Value = serde_json::from_str(&a.body).map_err(|e| format!("opsgenie: not JSON ({e})"))?;
    let d = &v["data"];
    let state = if d["status"].as_str() == Some("closed") {
        "resolved"
    } else if d["acknowledged"].as_bool() == Some(true) {
        "acknowledged"
    } else {
        "triggered"
    };
    let by = match state {
        "acknowledged" => d["report"]["acknowledgedBy"].as_str(),
        "resolved" => d["report"]["closedBy"].as_str().or(d["report"]["acknowledgedBy"].as_str()),
        _ => None,
    }
    .map(str::to_string);
    Ok(Remote { state: state.into(), by, comment: None, id: d["id"].as_str().map(str::to_string) })
}

/// Jira Service Management: the alert of the alias over the JSM Operations REST API.
pub fn jsm(o: &Opsgenie, key: &str) -> Result<Remote, String> {
    let (Some(cloud), Some(user), Some(token)) = (o.cloud_id.as_deref(), o.api_user.as_deref(), opt(&o.api_token)?) else {
        return Err("jsm: no cloud_id, api_user and api_token (an Atlassian API token, by reference) — the integration key cannot read, nothing to read back with".into());
    };
    let base = resolve(o.api_url.as_deref().unwrap_or(JSM_API_URL))?;
    let url = join(&base, &format!("api/{}/v1/alerts/alias?alias={}", pct(cloud), pct(key)));
    let r = get(&url, timeout(o.timeout_secs), o.retries).basic(user, &token);
    let a = match r.send() {
        Ok(a) => a,
        Err(e) if e.starts_with("http 404") => return Ok(Remote { state: "gone".into(), by: None, comment: None, id: None }),
        Err(e) => return Err(e),
    };
    let d: Value = serde_json::from_str(&a.body).map_err(|e| format!("jsm: not JSON ({e})"))?;
    let status = d["status"].as_str().unwrap_or("open");
    let state = if matches!(status, "closed" | "resolved") {
        "resolved"
    } else if status == "acked" || d["acknowledged"].as_bool() == Some(true) {
        "acknowledged"
    } else {
        "triggered"
    };
    let by = (state != "triggered").then(|| d["owner"].as_str().filter(|s| !s.is_empty()).map(str::to_string)).flatten();
    Ok(Remote { state: state.into(), by, comment: None, id: d["id"].as_str().map(str::to_string) })
}

/// Alertmanager: the alert of the `dedup_key` label; silenced = acknowledged.
pub fn alertmanager(a: &Alertmanager, key: &str) -> Result<Remote, String> {
    let base = resolve(&a.url)?;
    let auth = |r| am_auth(a, r);
    let url = join(&base, &format!("api/v2/alerts?filter={}", pct(&format!("dedup_key=\"{key}\""))));
    let got = auth(get(&url, timeout(a.timeout_secs), a.retries))?.send()?;
    let v: Value = serde_json::from_str(&got.body).map_err(|e| format!("alertmanager: not JSON ({e})"))?;
    let Some(al) = v.as_array().and_then(|l| l.iter().find(|x| x["labels"]["dedup_key"].as_str() == Some(key))) else {
        return Ok(Remote { state: "gone".into(), by: None, comment: None, id: None });
    };
    let silence = al["status"]["silencedBy"].as_array().and_then(|l| l.first()).and_then(Value::as_str).map(str::to_string);
    let Some(sid) = silence else {
        return Ok(Remote { state: "triggered".into(), by: None, comment: None, id: al["fingerprint"].as_str().map(str::to_string) });
    };
    let surl = join(&base, &format!("api/v2/silence/{}", pct(&sid)));
    let s: Value = auth(get(&surl, timeout(a.timeout_secs), a.retries))?.send().ok().and_then(|g| serde_json::from_str(&g.body).ok()).unwrap_or_default();
    Ok(Remote { state: "acknowledged".into(), by: s["createdBy"].as_str().map(str::to_string), comment: s["comment"].as_str().map(str::to_string), id: Some(sid) })
}

fn am_auth<'a>(a: &Alertmanager, mut r: Req<'a>) -> Result<Req<'a>, String> {
    if let Some(t) = opt(&a.token)? {
        r.headers.push(("Authorization".into(), format!("Bearer {t}")));
    } else if let Some(u) = &a.username {
        r = r.basic(u, &opt(&a.password)?.unwrap_or_default());
    }
    Ok(r)
}

/// The open alerts of the read-back kinds: `(channel name, state key, dedup key)`.
pub fn open_alerts(cfg: &Config, st: &State, channel: Option<&str>) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    for (name, c) in cfg.channel.iter().filter(|(n, _)| channel.is_none_or(|x| x == *n)) {
        let prefix = match c {
            Channel::Pagerduty(_) | Channel::Opsgenie(_) | Channel::SplunkOncall(_) => format!("{name}|"),
            Channel::Alertmanager(a) => format!("alertmanager:{}|", a.url),
            _ => continue,
        };
        for k in st.open.keys().filter(|k| k.starts_with(&prefix)) {
            out.push((name.clone(), k.clone(), k[prefix.len()..].to_string()));
        }
    }
    out
}

/// Read every open alert back and apply what came back (`dry_run`: read, applied nowhere).
pub fn sync(cfg: &Config, st: &mut State, channel: Option<&str>, dry_run: bool, ack: Acknowledger<'_>, note: Acknowledger<'_>, now: i64) -> Vec<AckRow> {
    let mut rows = Vec::new();
    for (name, skey, key) in open_alerts(cfg, st, channel) {
        let c = &cfg.channel[&name];
        let kind = c.kind().to_string();
        let mut row = AckRow { channel: name.clone(), kind: kind.clone(), key: key.clone(), state: None, by: None, action: "none".into(), detail: String::new() };
        let got = match c {
            Channel::Pagerduty(p) if p.api_token.is_none() => {
                row.action = "not read".into();
                row.detail = "no api_token: nothing to read back with".into();
                rows.push(row);
                continue;
            }
            Channel::Pagerduty(p) => pagerduty(p, &key),
            Channel::Opsgenie(o) => opsgenie(o, &key),
            Channel::SplunkOncall(o) => crate::splunkback::read(o, &key),
            Channel::Alertmanager(a) => alertmanager(a, &key),
            _ => continue,
        };
        let r = match got {
            Ok(r) => r,
            Err(e) => {
                row.action = if e.contains("nothing to read back with") { "not read".into() } else { "error".into() };
                row.detail = e;
                rows.push(row);
                continue;
            }
        };
        row.state = Some(r.state.clone());
        row.by = r.by.clone();
        let Some(o) = st.open.get(&skey).cloned() else { continue };
        let acked_now = r.state == "acknowledged" || r.state == "resolved" && r.by.is_some();
        if acked_now && o.synced.is_none() {
            let who = r.by.clone().unwrap_or_else(|| "?".into());
            let comment = format!("{} in {} ({name}) by {who}{}", r.state, title(&kind), r.comment.as_deref().map(|c| format!(": {c}")).unwrap_or_default());
            if dry_run {
                row.action = "would acknowledge".into();
                row.detail = comment;
            } else {
                let notices = st.acknowledge(&key, &who, &format!("{kind}:{name}"), &comment, now);
                let problems: Vec<(&str, &str)> = o.members.iter().filter_map(|m| m.split_once('/')).collect();
                let errs: Vec<String> = problems.iter().filter_map(|(t, a)| ack(t, a, &comment, &kind).err().map(|e| format!("{t}/{a}: {e}"))).collect();
                if errs.is_empty() {
                    row.action = "acknowledged".into();
                    row.detail = format!("{comment}; {} notice(s), {} problem(s)", notices.len(), problems.len());
                    if let Some(x) = st.open.get_mut(&skey) {
                        // a resolution's comment says so already
                        x.synced = Some(r.state.clone());
                    }
                } else {
                    row.action = "error".into();
                    row.detail = errs.join("; ");
                }
            }
        } else if r.state == "resolved" && o.synced.as_deref() != Some("resolved") {
            let comment = format!("resolved in {} ({name}){}", title(&kind), r.by.as_deref().map(|b| format!(" by {b}")).unwrap_or_default());
            if dry_run {
                row.action = "would note".into();
                row.detail = comment;
            } else {
                let errs: Vec<String> = o.members.iter().filter_map(|m| m.split_once('/')).filter_map(|(t, a)| note(t, a, &comment, &kind).err().map(|e| format!("{t}/{a}: {e}"))).collect();
                if errs.is_empty() {
                    row.action = "noted".into();
                    row.detail = format!("{comment}; moni's check ends the problem");
                    if let Some(x) = st.open.get_mut(&skey) {
                        x.synced = Some("resolved".into());
                    }
                } else {
                    row.action = "error".into();
                    row.detail = errs.join("; ");
                }
            }
        }
        if !dry_run {
            if let Some(x) = st.open.get_mut(&skey) {
                if x.remote_state.as_deref() != Some(&r.state) || x.id != r.id && r.id.is_some() {
                    x.remote_state = Some(r.state.clone());
                    if r.id.is_some() {
                        x.id = r.id.clone();
                    }
                    st.dirty = true;
                }
            }
            if matches!(row.action.as_str(), "acknowledged" | "noted") {
                st.dirty = true;
            }
        }
        rows.push(row);
    }
    rows
}

fn title(kind: &str) -> &str {
    match kind {
        "pagerduty" => "PagerDuty",
        "opsgenie" => "Opsgenie",
        "alertmanager" => "Alertmanager",
        "splunk-oncall" => "Splunk On-Call",
        k => k,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::Mock;
    use crate::{Event, Severity};
    use std::cell::RefCell;

    #[test]
    fn an_old_incident_does_not_answer_for_the_open_one() {
        let inc = |id: &str, status: &str, at: &str| serde_json::json!({"id": id, "status": status, "created_at": at});
        let old = inc("Q1", "resolved", "2026-12-01T10:00:00Z");
        let open = inc("Q3", "acknowledged", "2026-12-14T10:00:00Z");
        let late = inc("Q2", "resolved", "2026-12-20T10:00:00Z");
        assert_eq!(latest(&[old.clone(), open.clone(), late.clone()]).unwrap()["id"], "Q3");
        assert_eq!(latest(&[old, late]).unwrap()["id"], "Q2");
        assert!(latest(&[]).is_none());
    }

    fn cfg(pd: &Mock, og: &Mock, am: &Mock) -> Config {
        Config::parse(&format!(
            r#"
[channel.pd]
kind = "pagerduty"
routing_key = "env:AO_ACKB_PD_KEY"
api_token = "env:AO_ACKB_PD_TOKEN"
api_url = "{}"
retries = 0
[channel.og]
kind = "opsgenie"
api_key = "env:AO_ACKB_OG_KEY"
url = "{}"
retries = 0
[channel.am]
kind = "alertmanager"
url = "{}"
retries = 0
"#,
            pd.base(),
            og.base(),
            am.base()
        ))
        .unwrap()
    }

    // tests: sync acknowledgements
    #[test]
    fn acknowledgements_are_read_back_from_pagerduty_opsgenie_and_alertmanager_and_stop_the_notices() {
        std::env::set_var("AO_ACKB_PD_TOKEN", "pd-token");
        std::env::set_var("AO_ACKB_OG_KEY", "og-key");
        let pd = Mock::start(vec![(200, r#"{"incidents":[{"id":"Q1","status":"acknowledged","acknowledgements":[{"at":"2026-12-14T10:00:00Z","acknowledger":{"summary":"Alice"}}]}]}"#.into())]);
        let og = Mock::start(vec![(200, r#"{"data":{"id":"a-1","status":"open","acknowledged":false}}"#.into())]);
        let (alert, silence) = (r#"[{"labels":{"dedup_key":"moni.problem:disk/h2"},"fingerprint":"f1","status":{"state":"suppressed","silencedBy":["s-9"],"inhibitedBy":[]}}]"#, r#"{"id":"s-9","createdBy":"bob","comment":"looking"}"#);
        // the dry run and the run each ask for the alert, then its silence
        let am = Mock::start(vec![(200, alert.into()), (200, silence.into()), (200, alert.into()), (200, silence.into())]);
        let c = cfg(&pd, &og, &am);
        let mut st = State::default();
        let ev1 = Event::new("moni", "problem.opened", Severity::Error, "disk").field("trigger", "disk").field("asset", "h1");
        let ev2 = Event::new("moni", "problem.opened", Severity::Error, "disk").field("trigger", "disk").field("asset", "h2");
        st.set_open("pd", &ev1.dedup_key(), crate::state::Open { members: vec!["disk/h1".into()], ..Default::default() });
        st.set_open("og", &ev1.dedup_key(), crate::state::Open { members: vec!["disk/h1".into()], ..Default::default() });
        st.set_open(&format!("alertmanager:{}", am.base()), &ev2.dedup_key(), crate::state::Open { members: vec!["disk/h2".into()], ..Default::default() });
        st.notices.insert(crate::rota::notice_key("ops", &ev1.dedup_key()), crate::rota::Notice { policy: "ops".into(), dedup_key: ev1.dedup_key(), opened: 1, ..Default::default() });
        let acked = RefCell::new(Vec::new());
        let ack = |t: &str, a: &str, c: &str, by: &str| -> Result<String, String> {
            acked.borrow_mut().push(format!("{t}/{a} by {by}: {c}"));
            Ok("ok".into())
        };
        // a dry run reads and applies nothing
        let dry = sync(&c, &mut st.clone(), None, true, &ack, &ack, 100);
        assert!(dry.iter().any(|r| r.channel == "pd" && r.action == "would acknowledge"), "{dry:?}");
        assert!(acked.borrow().is_empty());
        let rows = sync(&c, &mut st, None, false, &ack, &ack, 100);
        let by = |ch: &str| rows.iter().find(|r| r.channel == ch).unwrap().clone();
        assert_eq!((by("pd").state.as_deref(), by("pd").by.as_deref(), by("pd").action.as_str()), (Some("acknowledged"), Some("Alice"), "acknowledged"));
        assert_eq!((by("og").state.as_deref(), by("og").action.as_str()), (Some("triggered"), "none"));
        assert_eq!((by("am").state.as_deref(), by("am").by.as_deref(), by("am").action.as_str()), (Some("acknowledged"), Some("bob"), "acknowledged"));
        // the requests are the documented ones
        let p = pd.last();
        assert_eq!(p.method, "GET");
        assert!(p.path.starts_with("/incidents?incident_key=moni.problem%3Adisk%2Fh1&date_range=all"), "{}", p.path);
        assert_eq!(p.header("authorization"), Some("Token token=pd-token"));
        assert_eq!(p.header("accept"), Some("application/vnd.pagerduty+json;version=2"));
        let o = og.last();
        assert!(o.path.starts_with("/v2/alerts/moni.problem%3Adisk%2Fh1?identifierType=alias"), "{}", o.path);
        assert_eq!(o.header("authorization"), Some("GenieKey og-key"));
        let reqs = am.requests();
        assert!(reqs[0].path.starts_with("/api/v2/alerts?filter=dedup_key%3D%22moni.problem%3Adisk%2Fh2%22"), "{}", reqs[0].path);
        assert_eq!(reqs[1].path, "/api/v2/silence/s-9");
        // shown on the notification, the notice stopped, the problems acknowledged once
        let n = &st.notices[&crate::rota::notice_key("ops", &ev1.dedup_key())];
        assert_eq!(n.acked.as_ref().map(|a| (a.by.as_str(), a.via.as_str())), Some(("Alice", "pagerduty:pd")));
        assert_eq!(st.open_of("pd", &ev1.dedup_key()).unwrap().remote_state.as_deref(), Some("acknowledged"));
        assert_eq!(acked.borrow().len(), 2, "{:?}", acked.borrow());
        let has = |w: &str| acked.borrow().iter().any(|a| a.contains(w));
        assert!(has("disk/h1 by pagerduty: acknowledged in PagerDuty (pd) by Alice"), "{:?}", acked.borrow());
        assert!(has("disk/h2 by alertmanager: acknowledged in Alertmanager (am) by bob: looking"), "{:?}", acked.borrow());
        let again = sync(&c, &mut st, Some("pd"), false, &ack, &ack, 200);
        assert_eq!(again[0].action, "none", "acknowledged once");
    }

    // tests: sync acknowledgements
    #[test]
    fn a_resolution_in_the_tool_is_noted_on_the_problem_once_after_its_acknowledgement() {
        std::env::set_var("AO_ACKB_VO", "x");
        let inc = |p: &str, by: &str| (200, format!(r#"{{"incidents":[{{"incidentNumber":"4","currentPhase":"{p}","entityId":"k","transitions":[{{"name":"{p}","by":"{by}"}}]}}]}}"#));
        let m = Mock::start(vec![inc("ACKED", "alice"), inc("RESOLVED", "bob"), inc("RESOLVED", "bob"), inc("RESOLVED", "bob")]);
        let c = Config::parse(&format!("[channel.vo]\nkind = \"splunk-oncall\"\napi_key = \"env:AO_ACKB_VO\"\nrouting_key = \"ops\"\napi_id = \"env:AO_ACKB_VO\"\napi_token = \"env:AO_ACKB_VO\"\napi_url = \"{}\"\nretries = 0\n", m.base())).unwrap();
        let mut st = State::default();
        st.set_open("vo", "k", crate::state::Open { members: vec!["disk/h1".into()], ..Default::default() });
        let (acks, notes) = (RefCell::new(Vec::new()), RefCell::new(Vec::new()));
        let keep = |l: &RefCell<Vec<String>>, c: &str| -> Result<String, String> {
            l.borrow_mut().push(c.to_string());
            Ok(String::new())
        };
        let (ack, note) = (|_: &str, _: &str, c: &str, _: &str| keep(&acks, c), |_: &str, _: &str, c: &str, _: &str| keep(&notes, c));
        let mut go = |dry: bool| sync(&c, &mut st, None, dry, &ack, &note, 1)[0].action.clone();
        assert_eq!([go(false), go(true), go(false), go(false)], ["acknowledged", "would note", "noted", "none"]);
        assert_eq!(*acks.borrow(), ["acknowledged in Splunk On-Call (vo) by alice"]);
        assert_eq!(*notes.borrow(), ["resolved in Splunk On-Call (vo) by bob"]);
    }

    // tests: sync acknowledgements
    #[test]
    fn without_an_api_token_or_on_jsm_nothing_is_read_and_it_says_why() {
        std::env::set_var("AO_ACKB_OG_KEY2", "k");
        let c = Config::parse("[channel.pd]\nkind = \"pagerduty\"\nrouting_key = \"env:X\"\n[channel.j]\nkind = \"opsgenie\"\nflavor = \"jsm\"\napi_key = \"env:AO_ACKB_OG_KEY2\"\n").unwrap();
        let mut st = State::default();
        st.set_open("pd", "k1", Default::default());
        st.set_open("j", "k1", Default::default());
        let rows = sync(&c, &mut st, None, false, &|_, _, _, _| Ok(String::new()), &|_, _, _, _| Ok(String::new()), 1);
        assert!(rows.iter().all(|r| r.action == "not read"), "{rows:?}");
        assert!(rows.iter().any(|r| r.detail.contains("no api_token")) && rows.iter().any(|r| r.detail.contains("no cloud_id, api_user and api_token")));
    }

    // tests: sync acknowledgements
    #[test]
    fn jsm_reads_the_alert_by_alias_over_the_operations_api_with_basic_auth() {
        std::env::set_var("AO_ACKB_JSM_KEY", "integration-key");
        std::env::set_var("AO_ACKB_JSM_TOKEN", "api-token");
        let m = Mock::start(vec![
            (200, r#"{"id":"a-1","status":"acked","acknowledged":true,"owner":"Carol Ops","alias":"k1"}"#.into()),
            (200, r#"{"id":"a-2","status":"closed","acknowledged":true,"owner":"Carol Ops"}"#.into()),
            (200, r#"{"id":"a-3","status":"open","acknowledged":false}"#.into()),
            (404, r#"{"message":"Alert does not exist"}"#.into()),
        ]);
        let c = Config::parse(&format!("[channel.j]\nkind = \"opsgenie\"\nflavor = \"jsm\"\napi_key = \"env:AO_ACKB_JSM_KEY\"\ncloud_id = \"0f1e-site\"\napi_user = \"ops@example.net\"\napi_token = \"env:AO_ACKB_JSM_TOKEN\"\napi_url = \"{}\"\nretries = 0\n", m.base())).unwrap();
        let Channel::Opsgenie(o) = &c.channel["j"] else { panic!() };
        let r = jsm(o, "disk h1").unwrap();
        assert_eq!((r.state.as_str(), r.by.as_deref(), r.id.as_deref()), ("acknowledged", Some("Carol Ops"), Some("a-1")));
        let got = m.last();
        assert_eq!(got.path, "/api/0f1e-site/v1/alerts/alias?alias=disk%20h1");
        let basic = format!("Basic {}", crate::http::b64(b"ops@example.net:api-token"));
        assert_eq!(got.header("authorization"), Some(basic.as_str()));
        assert_eq!(jsm(o, "k2").unwrap().state, "resolved");
        let open = jsm(o, "k3").unwrap();
        assert_eq!((open.state.as_str(), open.by), ("triggered", None));
        assert_eq!(jsm(o, "k4").unwrap().state, "gone");
        // the way back is of jsm only
        let e = Config::parse("[channel.o]\nkind = \"opsgenie\"\napi_key = \"env:K\"\ncloud_id = \"x\"\n").unwrap_err();
        assert!(e.to_string().contains("of flavor = \"jsm\" only"), "{e}");
    }
}
