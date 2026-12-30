//! THE WAY BACK FROM SPLUNK ON-CALL (VictorOps), read by `aoex ntfr sync
//! acknowledgements`: `GET <api_url>/api-public/v1/incidents` with the
//! headers `X-VO-Api-Id` and `X-VO-Api-Key` (a read-only API key) lists the
//! open, the acknowledged and the lately resolved incidents. The one whose
//! `entityId` is the dedup key is ours: `currentPhase` UNACKED | ACKED |
//! RESOLVED, the person in the last transition of that name
//! (`transitions[].by`, its `message` the comment). Source: the Splunk
//! On-Call public API, "Incidents: get current incident information".
//!
//! The key of the alert endpoint (`api_key`) cannot read: without `api_id`
//! and `api_token` the channel is not read back, and said so.
//!
//! Also here: the note a resolution made in a tool leaves on moni's problem
//! (`aoex moni add note`). moni closes a problem when its check says so,
//! never because somebody closed a ticket.

use serde_json::Value;

use crate::ackback::Remote;
use crate::channels::{opt, timeout, SplunkOncall};
use crate::http::{join, Req};
use crate::resolve;

pub const API_URL: &str = "https://api.victorops.com";

/// The incident of the dedup key.
pub fn read(o: &SplunkOncall, key: &str) -> Result<Remote, String> {
    let (Some(id), Some(token)) = (opt(&o.api_id)?, opt(&o.api_token)?) else {
        return Err("no api_id and api_token (a read-only API key of Splunk On-Call, by reference) — nothing to read back with".into());
    };
    let url = join(&resolve(o.api_url.as_deref().unwrap_or(API_URL))?, "api-public/v1/incidents");
    let r = Req { method: "GET", url: &url, headers: vec![("Accept".into(), "application/json".into()), ("X-VO-Api-Id".into(), id), ("X-VO-Api-Key".into(), token)], body: Vec::new(), content_type: "application/json", timeout: timeout(o.timeout_secs), retries: o.retries.unwrap_or(crate::http::RETRIES), keyed: false };
    let v: Value = serde_json::from_str(&r.send()?.body).map_err(|e| format!("splunk on-call: not JSON ({e})"))?;
    Ok(of(&v, key))
}

/// The newest incident of the key in the list.
fn of(v: &Value, key: &str) -> Remote {
    let num = |i: &Value| i["incidentNumber"].as_str().and_then(|n| n.parse::<u64>().ok()).or_else(|| i["incidentNumber"].as_u64()).unwrap_or(0);
    let Some(i) = v["incidents"].as_array().and_then(|l| l.iter().filter(|i| i["entityId"].as_str() == Some(key)).max_by_key(|i| num(i))) else {
        return Remote { state: "gone".into(), by: None, comment: None, id: None };
    };
    let phase = i["currentPhase"].as_str().unwrap_or("UNACKED");
    let state = match phase {
        "ACKED" => "acknowledged",
        "RESOLVED" => "resolved",
        _ => "triggered",
    };
    let last = i["transitions"].as_array().and_then(|l| l.iter().rev().find(|t| t["name"].as_str() == Some(phase)));
    let text = |k: &str| last.and_then(|t| t[k].as_str()).filter(|s| !s.is_empty()).map(str::to_string);
    // RESOLVED by the monitoring tool itself names nobody
    Remote { state: state.into(), by: if state == "triggered" { None } else { text("by").filter(|b| b != "SYSTEM") }, comment: if state == "triggered" { None } else { text("message") }, id: (num(i) > 0).then(|| num(i).to_string()) }
}

/// `aoex-moni add note --trigger T --asset A --comment C --by B`
/// (`AO_MONI_BIN` names another binary). A problem that is over already
/// needs no note.
pub fn moni_note(trigger: &str, asset: &str, comment: &str, by: &str) -> Result<String, String> {
    let bin = std::env::var("AO_MONI_BIN").ok().filter(|b| !b.trim().is_empty()).unwrap_or_else(|| "aoex-moni".into());
    let out = std::process::Command::new(&bin)
        .args(["add", "note", "--trigger", trigger, "--asset", asset, "--comment", comment, "--by", by])
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("{bin}: {e}"))?;
    let said = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)).trim().to_string();
    if out.status.success() || said.contains("no open problem") {
        Ok(said)
    } else {
        Err(if said.is_empty() { format!("{bin}: exit {}", out.status) } else { said })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::Mock;

    fn chan(m: &Mock, readable: bool) -> SplunkOncall {
        std::env::set_var("AO_VOB_ID", "vo-id");
        std::env::set_var("AO_VOB_KEY", "vo-read");
        let r = |v: &str| readable.then(|| format!("env:{v}"));
        SplunkOncall { api_key: "env:AO_VOB_KEY".into(), routing_key: "ops".into(), url: None, api_id: r("AO_VOB_ID"), api_token: r("AO_VOB_KEY"), api_url: Some(m.base()), timeout_secs: Some(5), retries: Some(0) }
    }

    // tests: sync acknowledgements
    #[test]
    fn the_incident_of_the_key_says_who_took_it_and_who_resolved_it() {
        let body = r#"{"incidents":[
          {"incidentNumber":"7","currentPhase":"RESOLVED","entityId":"k","transitions":[{"name":"ACKED","by":"old"},{"name":"RESOLVED","by":"old"}]},
          {"incidentNumber":"12","currentPhase":"ACKED","entityId":"k","transitions":[{"name":"ACKED","at":"2026-12-16T10:00:00Z","by":"alice","message":"looking"}]},
          {"incidentNumber":"13","currentPhase":"RESOLVED","entityId":"auto","transitions":[{"name":"RESOLVED","by":"SYSTEM"}]},
          {"incidentNumber":"14","currentPhase":"UNACKED","entityId":"new","transitions":[]}]}"#;
        let m = Mock::start(vec![(200, body.into())]);
        let o = chan(&m, true);
        let r = |k: &str| read(&o, k).unwrap();
        assert_eq!(r("k"), Remote { state: "acknowledged".into(), by: Some("alice".into()), comment: Some("looking".into()), id: Some("12".into()) }, "the newest incident of the key");
        assert_eq!((m.last().path.as_str(), m.last().header("x-vo-api-id"), m.last().header("x-vo-api-key")), ("/api-public/v1/incidents", Some("vo-id"), Some("vo-read")));
        assert_eq!((r("auto").state.as_str(), r("auto").by), ("resolved", None), "nobody resolved it there");
        assert_eq!((r("new").state.as_str(), r("other").state.as_str()), ("triggered", "gone"));
        assert!(read(&chan(&m, false), "k").unwrap_err().contains("nothing to read back with"));
    }
}
