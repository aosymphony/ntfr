//! ALERT INTAKE: alerts of third-party tools into the same routes, rotas and
//! escalation as AO's own events.
//!
//! ```toml
//! [intake.prom]                   # one intake per sender
//! format = "alertmanager"         # alertmanager | json | mail
//! source = "prom"                 # the family name its events carry (routes: `prom.*`)
//! key = "env:AO_NOTIFY_INTAKE_PROM"   # a REFERENCE: the shared secret of the listener
//! ```
//!
//! THE FORMATS:
//!
//! - `alertmanager`: Prometheus Alertmanager's webhook (version 4). Every
//!   alert of the message is one event `<source>.alert.firing` (or
//!   `.resolved`: a resolution), severity from its `severity` label (else
//!   warning), title = the `summary` annotation (else the alertname), text
//!   = `description`, the labels as label fields, the link = its
//!   generatorURL, dedup key `<source>.alert:<fingerprint>` (else the
//!   alertname and the labels).
//! - `json`: one event or a list: `kind` (default `alert.firing`),
//!   `severity`, `title` (required), `text`, `fields`, `labels`, `link`,
//!   `action` (`trigger` | `resolve`), `dedup_key`. The source is always the
//!   intake's: a sender cannot speak for an AO family.
//! - `mail`: an RFC 5322 message (a mail server's pipe): the subject is the
//!   title (`[critical]`, `[warning]` … in it set the severity; a subject
//!   starting `RESOLVED` or `[RESOLVED]` resolves), the plain body the text,
//!   the sender the field `from`; dedup key = the subject without its marks.
//!
//! TWO WAYS IN: `aoex ntfr receive alerts --intake NAME --file F` (no
//! daemon: a mail server's pipe, a cron job, a test — the file or stdin),
//! and the listener `aoex ntfr serve` (`POST /intake/<name>`, the key as
//! `Authorization: Bearer <key>`), which the estate switches on only on
//! the USER's decision: it is not started by any install.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::Value;

use crate::{Action, Event, Severity};

/// `alertmanager | json | mail`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Alertmanager,
    Json,
    Mail,
}

impl Format {
    pub fn word(self) -> &'static str {
        match self {
            Format::Alertmanager => "alertmanager",
            Format::Json => "json",
            Format::Mail => "mail",
        }
    }
}

/// One `[intake.<name>]`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Intake {
    pub format: Format,
    /// the family name its events carry
    pub source: String,
    /// a REFERENCE: the listener's shared secret (`receive alerts` reads a
    /// file the caller already trusts and needs none)
    #[serde(default)]
    pub key: Option<String>,
    /// the largest message taken, in bytes (default 1 MiB)
    #[serde(default)]
    pub max_bytes: Option<usize>,
}

const MAX_BYTES: usize = 1 << 20;

impl Intake {
    pub fn max_bytes(&self) -> usize {
        self.max_bytes.unwrap_or(MAX_BYTES)
    }
    pub fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.source.is_empty() || !self.source.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') {
            out.push(format!("source `{}`: lower-case letters, digits and -", self.source));
        }
        if crate::is_defaults(&self.source) {
            out.push(format!("source `{}` is the notifier's own", self.source));
        }
        if let Some(k) = &self.key {
            if !crate::is_reference(k) {
                out.push("key is a secret — give it by reference (env:, file:, vault:, credential:, safe://)".into());
            }
        }
        out
    }
}

/// The events of one message.
pub fn events(i: &Intake, body: &[u8]) -> Result<Vec<Event>, String> {
    if body.len() > i.max_bytes() {
        return Err(format!("the message is {} bytes, more than the intake takes ({})", body.len(), i.max_bytes()));
    }
    match i.format {
        Format::Alertmanager => alertmanager(&i.source, &serde_json::from_slice(body).map_err(|e| format!("not JSON: {e}"))?),
        Format::Json => json_events(&i.source, &serde_json::from_slice(body).map_err(|e| format!("not JSON: {e}"))?),
        Format::Mail => mail(&i.source, &String::from_utf8_lossy(body)).map(|e| vec![e]),
    }
}

fn s(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or_default().to_string()
}

/// Alertmanager's webhook message.
pub fn alertmanager(source: &str, v: &Value) -> Result<Vec<Event>, String> {
    let alerts = v["alerts"].as_array().ok_or("an Alertmanager message has `alerts`")?;
    let mut out = Vec::new();
    for a in alerts {
        let labels: BTreeMap<String, String> = a["labels"].as_object().map(|m| m.iter().filter_map(|(k, x)| x.as_str().map(|x| (k.clone(), x.to_string()))).collect()).unwrap_or_default();
        let name = labels.get("alertname").cloned().unwrap_or_else(|| "alert".into());
        let resolved = s(a, "status") == "resolved";
        let sev = labels.get("severity").and_then(|x| Severity::parse(x).ok()).unwrap_or(Severity::Warning);
        let title = Some(s(&a["annotations"], "summary")).filter(|x| !x.is_empty()).unwrap_or_else(|| name.clone());
        let mut ev = Event::new(source, if resolved { "alert.resolved" } else { "alert.firing" }, sev, &title).text(&s(&a["annotations"], "description"));
        for (k, x) in &labels {
            ev = ev.label(k, x);
        }
        ev = ev.field("alertname", &name).link(&s(a, "generatorURL"));
        let fp = s(a, "fingerprint");
        let key = if fp.is_empty() { labels.iter().map(|(k, x)| format!("{k}={x}")).collect::<Vec<_>>().join(",") } else { fp };
        ev = ev.dedup(&format!("{source}.alert:{key}"));
        if let Some(t) = a["startsAt"].as_str().filter(|_| !resolved) {
            if let Ok(t) = chrono::DateTime::parse_from_rfc3339(t) {
                ev.at = t.with_timezone(&chrono::Utc).to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
            }
        }
        out.push(ev.action(if resolved { Action::Resolve } else { Action::Trigger }));
    }
    Ok(out)
}

/// The generic JSON form: one event or a list.
pub fn json_events(source: &str, v: &Value) -> Result<Vec<Event>, String> {
    let list: Vec<&Value> = match v {
        Value::Array(a) => a.iter().collect(),
        Value::Object(_) => vec![v],
        _ => return Err("an event is a JSON object (or a list of them)".into()),
    };
    let mut out = Vec::new();
    for (i, e) in list.into_iter().enumerate() {
        let title = s(e, "title");
        if title.is_empty() {
            return Err(format!("event {}: `title` is missing", i + 1));
        }
        let kind = Some(s(e, "kind")).filter(|k| !k.is_empty()).unwrap_or_else(|| "alert.firing".into());
        if !kind.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_') {
            return Err(format!("event {}: kind `{kind}`: letters, digits, . - _", i + 1));
        }
        let sev = match e["severity"].as_str() {
            Some(x) => Severity::parse(x).map_err(|m| format!("event {}: {m}", i + 1))?,
            None => Severity::Warning,
        };
        let mut ev = Event::new(source, &kind, sev, &title).text(&s(e, "text")).link(&s(e, "link"));
        for (k, x) in e["fields"].as_object().into_iter().flatten() {
            ev = ev.field(k, x.as_str().unwrap_or(&x.to_string()));
        }
        for (k, x) in e["labels"].as_object().into_iter().flatten() {
            ev = ev.label(k, x.as_str().unwrap_or(&x.to_string()));
        }
        if let Some(a) = e["action"].as_str() {
            ev = ev.action(Action::parse(a).map_err(|m| format!("event {}: {m}", i + 1))?);
        }
        if let Some(k) = e["dedup_key"].as_str().filter(|k| !k.is_empty()) {
            // a sender's key stays under its intake's name
            ev = ev.dedup(&format!("{source}.{}", k.trim_start_matches(&format!("{source}."))));
        }
        out.push(ev);
    }
    Ok(out)
}

/// A mail: subject, sender, the plain body.
pub fn mail(source: &str, raw: &str) -> Result<Event, String> {
    let (head, body) = raw.split_once("\r\n\r\n").or_else(|| raw.split_once("\n\n")).unwrap_or((raw, ""));
    // unfold the header lines
    let mut headers: Vec<(String, String)> = Vec::new();
    for l in head.lines() {
        if l.starts_with(' ') || l.starts_with('\t') {
            if let Some(last) = headers.last_mut() {
                last.1.push(' ');
                last.1.push_str(l.trim());
            }
        } else if let Some((k, v)) = l.split_once(':') {
            headers.push((k.trim().to_ascii_lowercase(), v.trim().to_string()));
        }
    }
    let h = |k: &str| headers.iter().find(|(x, _)| x == k).map(|(_, v)| v.clone()).unwrap_or_default();
    let subject = h("subject");
    if subject.is_empty() {
        return Err("a mail without a subject".into());
    }
    if h("content-type").to_ascii_lowercase().starts_with("multipart/") {
        return Err("a multipart mail: send the alert as plain text".into());
    }
    let low = subject.to_ascii_lowercase();
    let resolved = low.starts_with("resolved") || low.starts_with("[resolved]");
    let sev = ["critical", "error", "warning", "info"].iter().find(|w| low.contains(&format!("[{w}]"))).and_then(|w| Severity::parse(w).ok()).unwrap_or(Severity::Warning);
    // the subject without its marks: what a trigger and its resolution share
    let mut core = subject.clone();
    for m in ["[RESOLVED]", "RESOLVED:", "RESOLVED", "[resolved]", "Resolved:", "[critical]", "[error]", "[warning]", "[info]", "[CRITICAL]", "[ERROR]", "[WARNING]", "[INFO]"] {
        core = core.replace(m, "");
    }
    let core = core.split_whitespace().collect::<Vec<_>>().join(" ");
    let text: String = body.chars().take(8000).collect();
    let ev = Event::new(source, if resolved { "mail.resolved" } else { "mail.received" }, sev, &core).text(text.trim()).field("from", &h("from")).field("message_id", &h("message-id"));
    Ok(ev.dedup(&format!("{source}.mail:{core}")).action(if resolved { Action::Resolve } else { Action::Trigger }))
}

/// Does the presented key match the intake's (constant time)?
pub fn key_matches(i: &Intake, presented: &str) -> Result<bool, String> {
    let Some(k) = &i.key else { return Ok(false) };
    let want = crate::resolve(k)?;
    let (a, b) = (want.as_bytes(), presented.as_bytes());
    Ok(a.len() == b.len() && !a.is_empty() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn intake(format: &str) -> Intake {
        toml::from_str(&format!("format = \"{format}\"\nsource = \"prom\"\nkey = \"env:AO_INTAKE_TEST_KEY\"\n")).unwrap()
    }

    // tests: receive alerts
    #[test]
    fn an_alertmanager_message_is_one_event_per_alert_with_its_resolution() {
        let body = br#"{"version":"4","status":"firing","receiver":"ao","alerts":[
          {"status":"firing","labels":{"alertname":"DiskFull","severity":"critical","instance":"h1"},"annotations":{"summary":"disk full on h1","description":"95 %"},"startsAt":"2026-12-23T09:58:00Z","generatorURL":"http://prom/graph","fingerprint":"abc1"},
          {"status":"resolved","labels":{"alertname":"Load","instance":"h2"},"annotations":{},"fingerprint":"abc2"}]}"#;
        let evs = events(&intake("alertmanager"), body).unwrap();
        assert_eq!(evs.len(), 2);
        let (a, b) = (&evs[0], &evs[1]);
        assert_eq!((a.name().as_str(), a.severity, a.title.as_str(), a.dedup_key().as_str(), a.at.as_str()), ("prom.alert.firing", Severity::Critical, "disk full on h1", "prom.alert:abc1", "2026-12-23T09:58:00Z"));
        assert_eq!((a.fields["instance"].as_str(), a.link.as_deref(), a.labels.contains(&"instance".to_string())), ("h1", Some("http://prom/graph"), true));
        assert_eq!((b.action, b.severity, b.title.as_str(), b.dedup_key().as_str()), (Action::Resolve, Severity::Warning, "Load", "prom.alert:abc2"));
        assert!(events(&intake("alertmanager"), b"{}").unwrap_err().contains("alerts"));
        let big = Intake { max_bytes: Some(10), ..intake("alertmanager") };
        assert!(events(&big, body).unwrap_err().contains("more than the intake takes"));
    }

    // tests: receive alerts
    #[test]
    fn a_json_event_keeps_its_intakes_source_and_a_mail_its_subject() {
        let evs = events(&intake("json"), br#"[{"source":"wfen","kind":"backup.failed","severity":"error","title":"nas backup failed","fields":{"asset":"nas1"},"dedup_key":"nas1"},{"title":"t","action":"resolve"}]"#).unwrap();
        assert_eq!((evs[0].name().as_str(), evs[0].fields["asset"].as_str(), evs[0].dedup_key().as_str()), ("prom.backup.failed", "nas1", "prom.nas1"));
        assert_eq!(evs[1].action, Action::Resolve);
        assert!(events(&intake("json"), br#"{"kind":"x"}"#).unwrap_err().contains("`title` is missing"));
        assert!(events(&intake("json"), br#"{"title":"t","kind":"a b"}"#).unwrap_err().contains("kind `a b`"));
        let m = mail("zbx", "From: zabbix@example.com\r\nSubject: [critical] Disk full\r\n on db1\r\n\r\nfree 2 %\r\n").unwrap();
        assert_eq!((m.name().as_str(), m.severity, m.title.as_str(), m.text.as_str(), m.fields["from"].as_str()), ("zbx.mail.received", Severity::Critical, "Disk full on db1", "free 2 %", "zabbix@example.com"));
        let r = mail("zbx", "Subject: RESOLVED: [critical] Disk full on db1\n\nok\n").unwrap();
        assert_eq!((r.action, r.dedup_key()), (Action::Resolve, m.dedup_key()));
        assert!(mail("zbx", "From: x\n\nbody").unwrap_err().contains("subject"));
    }

    // tests: serve
    #[test]
    fn the_key_is_checked_in_constant_time_and_a_plain_key_is_refused() {
        std::env::set_var("AO_INTAKE_TEST_KEY", "s3cret");
        let i = intake("json");
        assert!(key_matches(&i, "s3cret").unwrap() && !key_matches(&i, "s3cres").unwrap() && !key_matches(&i, "").unwrap());
        let plain: Intake = toml::from_str("format = \"json\"\nsource = \"Prom\"\nkey = \"hunter2\"\n").unwrap();
        let p = plain.problems().join("; ");
        assert!(p.contains("by reference") && p.contains("source `Prom`"), "{p}");
    }
}
