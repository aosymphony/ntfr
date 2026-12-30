//! SMS and push: Twilio (Programmable Messaging), AWS SNS (Publish, signed
//! with SigV4), ntfy (JSON publish) and Gotify (application message).

use serde_json::{json, Value};

use crate::channels::{opt, timeout, Gotify, Ntfy, Sns, Twilio};
use crate::http::{join, pct, Req};
use crate::{resolve, Action, Event, Severity};

/// The short text an SMS carries (≤ 300 characters).
pub fn sms_text(ev: &Event) -> String {
    let subject = ev.subject();
    let mut t = format!("[AO] {}", ev.head());
    if !subject.is_empty() && !ev.title.contains(&subject) {
        t.push_str(&format!(" — {subject}"));
    }
    t.push_str(&format!(" ({} {})", ev.source, ev.host));
    t.chars().take(300).collect()
}

// ── Twilio ─────────────────────────────────────────────────────────────

pub const TWILIO_URL: &str = "https://api.twilio.com";

pub(crate) fn twilio(t: &Twilio, ev: &Event) -> Result<String, String> {
    let token = resolve(&t.auth_token)?;
    let sid = resolve(&t.account_sid)?;
    let url = join(t.url.as_deref().unwrap_or(TWILIO_URL), &format!("2010-04-01/Accounts/{}/Messages.json", pct(&sid)));
    let body = sms_text(ev);
    let (mut said, mut refused) = (Vec::new(), Vec::new());
    for to in &t.to {
        let mut pairs = vec![("To", to.as_str()), ("Body", body.as_str())];
        match (&t.messaging_service_sid, &t.from) {
            (Some(m), _) => pairs.push(("MessagingServiceSid", m.as_str())),
            (None, Some(f)) => pairs.push(("From", f.as_str())),
            (None, None) => return Err("twilio: `from` or `messaging_service_sid` is missing".into()),
        }
        let a = Req::form(&url, &pairs).limits(timeout(t.timeout_secs), t.retries).basic(&sid, &token).send();
        let a = match a {
            Ok(a) => a,
            Err(e) => {
                refused.push(format!("{to}: {e}"));
                continue;
            }
        };
        let v: Value = serde_json::from_str(&a.body).unwrap_or_default();
        said.push(format!("{to} {}", v["sid"].as_str().unwrap_or(&format!("http {}", a.status))));
    }
    all_of(said, refused)
}

/// One number that is refused does not stop the others; it is said. Nobody
/// reached is the error.
fn all_of(said: Vec<String>, refused: Vec<String>) -> Result<String, String> {
    match (said.is_empty(), refused.is_empty()) {
        (true, false) => Err(refused.join("; ")),
        (_, true) => Ok(said.join(", ")),
        _ => Ok(format!("{}; REFUSED for {} of {}: {}", said.join(", "), refused.len(), said.len() + refused.len(), refused.join("; "))),
    }
}

// ── AWS SNS ────────────────────────────────────────────────────────────

/// AWS Signature Version 4: the `Authorization` header for one request,
/// from `fndn_prim::sigv4` (the fleet's one signer). `headers` are the
/// signed ones (the session token among them when there is one).
#[allow(clippy::too_many_arguments)]
pub fn sigv4(method: &str, path: &str, query: &str, headers: &[(&str, &str)], payload: &[u8], region: &str, service: &str, amz_date: &str, key_id: &str, secret: &str) -> String {
    use fndn_prim::sigv4 as v4;
    let time = v4::AmzDate::parse(amz_date).unwrap_or_else(v4::AmzDate::now);
    v4::authorization_for(method, path, query, headers, &v4::sha256_hex(payload), &v4::Credentials::new(key_id, secret), region, service, &time)
}

fn authority(url: &str) -> String {
    url.split_once("://").map(|(_, r)| r).unwrap_or(url).split('/').next().unwrap_or_default().to_string()
}

pub(crate) fn sns(s: &Sns, ev: &Event) -> Result<String, String> {
    let key_id = resolve(&s.access_key_id)?;
    let secret = resolve(&s.secret_access_key)?;
    let session = opt(&s.session_token)?;
    let url = s.url.clone().unwrap_or_else(|| format!("https://sns.{}.amazonaws.com/", s.region));
    let host = authority(&url);
    let text = sms_text(ev);
    let targets: Vec<(&str, String)> = match &s.topic_arn {
        Some(t) => vec![("TopicArn", t.clone())],
        None => s.phone_numbers.iter().map(|p| ("PhoneNumber", p.clone())).collect(),
    };
    let (mut said, mut refused) = (Vec::new(), Vec::new());
    for (what, target) in targets {
        let mut pairs: Vec<(&str, String)> = vec![("Action", "Publish".into()), ("Version", "2010-03-31".into()), (what, target.clone())];
        if what == "TopicArn" {
            pairs.push(("Subject", format!("[AO] {}", ev.head()).chars().take(100).collect()));
            pairs.push(("Message", format!("{}\n\n{}", ev.head(), ev.body())));
        } else {
            pairs.push(("Message", text.clone()));
            pairs.push(("MessageAttributes.entry.1.Name", "AWS.SNS.SMS.SMSType".into()));
            pairs.push(("MessageAttributes.entry.1.Value.DataType", "String".into()));
            pairs.push(("MessageAttributes.entry.1.Value.StringValue", s.sms_type.clone().unwrap_or_else(|| "Transactional".into())));
            if let Some(id) = &s.sender_id {
                pairs.push(("MessageAttributes.entry.2.Name", "AWS.SNS.SMS.SenderID".into()));
                pairs.push(("MessageAttributes.entry.2.Value.DataType", "String".into()));
                pairs.push(("MessageAttributes.entry.2.Value.StringValue", id.clone()));
            }
        }
        let refs: Vec<(&str, &str)> = pairs.iter().map(|(k, v)| (*k, v.as_str())).collect();
        let mut r = Req::form(&url, &refs).limits(timeout(s.timeout_secs), s.retries);
        let amz_date = chrono::Utc::now().format("%Y%m%dT%H%M%SZ").to_string();
        let mut signed: Vec<(&str, &str)> = vec![("content-type", "application/x-www-form-urlencoded"), ("host", &host), ("x-amz-date", &amz_date)];
        if let Some(t) = &session {
            signed.push(("x-amz-security-token", t));
        }
        let path = match url.split_once("://").map(|(_, r)| r).and_then(|r| r.find('/').map(|i| &r[i..])) {
            Some(p) if !p.is_empty() => p.to_string(),
            _ => "/".into(),
        };
        let auth = sigv4("POST", &path, "", &signed, &r.body, &s.region, "sns", &amz_date, &key_id, &secret);
        r = r.header("X-Amz-Date", &amz_date).header("Authorization", &auth);
        if let Some(t) = &session {
            r = r.header("X-Amz-Security-Token", t);
        }
        let a = match r.send() {
            Ok(a) => a,
            Err(e) => {
                refused.push(format!("{target}: {e}"));
                continue;
            }
        };
        let id = a.body.split("<MessageId>").nth(1).and_then(|x| x.split("</MessageId>").next()).unwrap_or_default().to_string();
        said.push(format!("{target} {}", if id.is_empty() { format!("http {}", a.status) } else { id }));
    }
    all_of(said, refused)
}

// ── ntfy ───────────────────────────────────────────────────────────────

pub const NTFY_URL: &str = "https://ntfy.sh";

/// 5 critical · 4 error · 3 warning · 2 info (and a resolution)
fn ntfy_priority(ev: &Event) -> u8 {
    match (ev.action, ev.severity) {
        (Action::Resolve, _) | (_, Severity::Info) => 2,
        (_, Severity::Warning) => 3,
        (_, Severity::Error) => 4,
        (_, Severity::Critical) => 5,
    }
}

pub fn ntfy_payload(n: &Ntfy, ev: &Event) -> Value {
    let mark = match (ev.action, ev.severity) {
        (Action::Resolve, _) => "white_check_mark",
        (_, Severity::Info) => "information_source",
        (_, Severity::Warning) => "warning",
        _ => "rotating_light",
    };
    let tags: Vec<String> = std::iter::once(mark.to_string()).chain(n.tags.iter().cloned()).chain([ev.source.clone()]).collect();
    let mut v = json!({ "topic": n.topic, "title": ev.head(), "message": ev.body(), "priority": ntfy_priority(ev), "tags": tags });
    if let Some(l) = &ev.link {
        v["click"] = json!(l);
    }
    // the signed acknowledge link as a button ([`crate::acklink`])
    if let Some(a) = ev.fields.get("acknowledge") {
        v["actions"] = json!([{ "action": "view", "label": "Acknowledge", "url": a, "clear": true }]);
    }
    v
}

pub(crate) fn ntfy(n: &Ntfy, ev: &Event) -> Result<String, String> {
    let base = resolve(n.url.as_deref().unwrap_or(NTFY_URL))?;
    let mut r = Req::json("POST", &base, &ntfy_payload(n, ev)).limits(timeout(n.timeout_secs), n.retries);
    if let Some(t) = opt(&n.token)? {
        r = r.header("Authorization", &format!("Bearer {t}"));
    } else if let Some(u) = &n.username {
        r = r.basic(u, &opt(&n.password)?.unwrap_or_default());
    }
    let a = r.send()?;
    let v: Value = serde_json::from_str(&a.body).unwrap_or_default();
    Ok(format!("http {} {}", a.status, v["id"].as_str().unwrap_or_default()).trim().to_string())
}

// ── Gotify ─────────────────────────────────────────────────────────────

pub fn gotify_payload(ev: &Event) -> Value {
    let priority = match (ev.action, ev.severity) {
        (Action::Resolve, _) | (_, Severity::Info) => 2,
        (_, Severity::Warning) => 5,
        (_, Severity::Error) => 8,
        (_, Severity::Critical) => 10,
    };
    let mut v = json!({ "title": ev.head(), "message": ev.body(), "priority": priority });
    if let Some(l) = &ev.link {
        v["extras"] = json!({ "client::notification": { "click": { "url": l } } });
    }
    v
}

pub(crate) fn gotify(g: &Gotify, ev: &Event) -> Result<String, String> {
    let base = resolve(&g.url)?;
    let token = resolve(&g.token)?;
    let a = Req::json("POST", &join(&base, "message"), &gotify_payload(ev)).limits(timeout(g.timeout_secs), g.retries).header("X-Gotify-Key", &token).send()?;
    let v: Value = serde_json::from_str(&a.body).unwrap_or_default();
    Ok(format!("http {} {}", a.status, v["id"].as_i64().map(|i| format!("message {i}")).unwrap_or_default()).trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::channels::{send, Channel};
    use crate::testkit::Mock;

    fn ev() -> Event {
        Event::new("moni", "problem.opened", Severity::Critical, "disk full on h1").field("trigger", "disk").field("asset", "h1")
    }

    #[test]
    fn a_wrong_number_does_not_stop_the_message_to_the_others() {
        let m = Mock::start(vec![(400, "{\"message\":\"not a mobile number\"}".into()), (201, "{\"sid\":\"SM2\"}".into())]);
        std::env::set_var("AO_NOTIFY_TEST_TW2", "tw-token");
        let t = Twilio { account_sid: "AC1".into(), auth_token: "env:AO_NOTIFY_TEST_TW2".into(), from: Some("+491".into()), messaging_service_sid: None, to: vec!["+492".into(), "+493".into()], url: Some(m.base()), timeout_secs: Some(5), retries: Some(0) };
        let said = send(&Channel::Twilio(t), &ev()).unwrap();
        assert!(said.contains("+493 SM2") && said.contains("REFUSED for 1 of 2: +492: http 400"), "{said}");
        assert_eq!(m.requests().len(), 2);
    }

    #[test]
    fn sigv4_matches_the_aws_test_suite() {
        // aws-sig-v4-test-suite get-vanilla
        let a = sigv4("GET", "/", "", &[("host", "example.amazonaws.com"), ("x-amz-date", "20150830T123600Z")], b"", "us-east-1", "service", "20150830T123600Z", "AKIDEXAMPLE", "wJalrXUtnFEMI/K7MDENG+bPxRfiCYEXAMPLEKEY");
        assert_eq!(a, "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20150830/us-east-1/service/aws4_request,SignedHeaders=host;x-amz-date,Signature=5fa00fa31553b73ebf1942676e86291e8372ff2a2260956d9b8aae1d763fbf31");
    }

    #[test]
    fn sns_publishes_an_sms_signed_with_sigv4() {
        let m = Mock::start(vec![(200, "<PublishResponse><PublishResult><MessageId>m-1</MessageId></PublishResult></PublishResponse>".into())]);
        std::env::set_var("AO_NOTIFY_TEST_AWS", "wJalrXUtnFEMI/K7MDENG+bPxRfiCYEXAMPLEKEY");
        let s = Sns { region: "eu-central-1".into(), access_key_id: "AKIDEXAMPLE".into(), secret_access_key: "env:AO_NOTIFY_TEST_AWS".into(), session_token: None, phone_numbers: vec!["+4915100000000".into()], topic_arn: None, sms_type: None, sender_id: None, url: Some(m.url("/")), timeout_secs: Some(5), retries: None };
        assert_eq!(send(&Channel::Sns(s.clone()), &ev()).unwrap(), "+4915100000000 m-1");
        let g = m.last();
        let date = g.header("x-amz-date").unwrap().to_string();
        let host = m.base().trim_start_matches("http://").to_string();
        let want = sigv4("POST", "/", "", &[("content-type", "application/x-www-form-urlencoded"), ("host", &host), ("x-amz-date", &date)], g.body.as_bytes(), "eu-central-1", "sns", &date, "AKIDEXAMPLE", "wJalrXUtnFEMI/K7MDENG+bPxRfiCYEXAMPLEKEY");
        assert_eq!(g.header("authorization"), Some(want.as_str()), "AWS recomputes the same signature");
        assert!(g.header("authorization").unwrap().contains(&format!("/{}/eu-central-1/sns/aws4_request", &date[..8])));
        assert!(g.body.contains("Action=Publish") && g.body.contains("PhoneNumber=%2B4915100000000"), "{}", g.body);
        assert!(g.body.contains("Message=%5BAO%5D%20%5BCRITICAL%5D%20disk%20full%20on%20h1"), "{}", g.body);
        assert!(g.body.contains("StringValue=Transactional"));
    }

    #[test]
    fn twilio_sends_a_form_per_number_with_basic_auth() {
        let m = Mock::start(vec![(201, r#"{"sid":"SM1"}"#.into()), (201, r#"{"sid":"SM2"}"#.into())]);
        std::env::set_var("AO_NOTIFY_TEST_TW", "tw-token");
        let t = Twilio { account_sid: "AC123".into(), auth_token: "env:AO_NOTIFY_TEST_TW".into(), from: Some("+15005550006".into()), messaging_service_sid: None, to: vec!["+491".into(), "+492".into()], url: Some(m.base()), timeout_secs: Some(5), retries: None };
        assert_eq!(send(&Channel::Twilio(t), &ev()).unwrap(), "+491 SM1, +492 SM2");
        let r = m.requests();
        assert_eq!(r[0].path, "/2010-04-01/Accounts/AC123/Messages.json");
        assert_eq!(r[0].header("authorization"), Some(format!("Basic {}", crate::http::b64(b"AC123:tw-token")).as_str()));
        assert_eq!(r[0].header("content-type"), Some("application/x-www-form-urlencoded"));
        assert!(r[1].body.starts_with("To=%2B492&Body=%5BAO%5D") && r[1].body.ends_with("&From=%2B15005550006"), "{}", r[1].body);
    }

    #[test]
    fn ntfy_and_gotify() {
        let m = Mock::start(vec![(200, r#"{"id":"n1"}"#.into())]);
        std::env::set_var("AO_NOTIFY_TEST_NTFY", "tk_x");
        let n = Ntfy { url: Some(m.base()), topic: "ao-alerts".into(), token: Some("env:AO_NOTIFY_TEST_NTFY".into()), username: None, password: None, tags: vec![], timeout_secs: Some(5), retries: None };
        assert_eq!(send(&Channel::Ntfy(n), &ev()).unwrap(), "http 200 n1");
        let g = m.last();
        assert_eq!(g.header("authorization"), Some("Bearer tk_x"));
        let v = g.json();
        assert_eq!((v["topic"].as_str(), v["priority"].as_u64()), (Some("ao-alerts"), Some(5)));
        let m = Mock::start(vec![(200, r#"{"id":7}"#.into())]);
        std::env::set_var("AO_NOTIFY_TEST_GOT", "A1");
        let g = Gotify { url: m.base(), token: "env:AO_NOTIFY_TEST_GOT".into(), timeout_secs: Some(5), retries: None };
        assert_eq!(send(&Channel::Gotify(g), &ev()).unwrap(), "http 200 message 7");
        let got = m.last();
        assert_eq!((got.path.as_str(), got.header("x-gotify-key")), ("/message", Some("A1")));
        assert_eq!(got.json()["priority"], 10);
    }
}
