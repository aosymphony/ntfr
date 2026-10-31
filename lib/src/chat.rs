//! The webhook and the chat destinations: a generic JSON webhook (Bearer
//! token, HMAC-SHA256 signature), Slack (Block Kit), Microsoft Teams
//! (Workflows webhook, Adaptive Card), Mattermost (attachment) and Matrix
//! (client-server API room message).

use serde_json::{json, Value};

use crate::channels::{opt, timeout, Chat, Flavor, Mattermost, Matrix, Slack, Teams, Webhook};
use crate::http::{hex, hmac_sha256, join, pct, Req};
use crate::{resolve, Action, Event, Severity};

/// The colour a message carries: green for a resolution, else by severity.
pub(crate) fn colour(ev: &Event) -> &'static str {
    match (ev.action, ev.severity) {
        (Action::Resolve, _) => "#2eb67d",
        (_, Severity::Info) => "#36a3d9",
        (_, Severity::Warning) => "#ecb22e",
        (_, Severity::Error) => "#e01e5a",
        (_, Severity::Critical) => "#8b0000",
    }
}

// ── webhook ────────────────────────────────────────────────────────────

/// The signature a receiver checks: `sha256=` + hex HMAC-SHA256 of
/// `<timestamp>.<body>` with the shared secret.
pub fn signature(secret: &str, timestamp: &str, body: &str) -> String {
    format!("sha256={}", hex(&hmac_sha256(secret.as_bytes(), format!("{timestamp}.{body}").as_bytes())))
}

pub(crate) fn webhook(w: &Webhook, ev: &Event) -> Result<String, String> {
    let url = resolve(&w.url)?;
    let body = ev.to_json().to_string();
    let mut r = Req::json("POST", &url, &Value::Null).limits(timeout(w.timeout_secs), w.retries);
    r.body = body.clone().into_bytes();
    for (k, v) in &w.headers {
        r = r.header(k, v);
    }
    if let Some(t) = opt(&w.token)? {
        r = r.header("Authorization", &format!("Bearer {t}"));
    }
    if let Some(secret) = opt(&w.hmac_secret)? {
        let ts = chrono::Utc::now().timestamp().to_string();
        r = r.header("X-AO-Timestamp", &ts).header("X-AO-Signature", &signature(&secret, &ts, &body));
    }
    r = r.header("X-AO-Event", &ev.name());
    r.send().map(|a| format!("http {}", a.status))
}

// ── Slack ──────────────────────────────────────────────────────────────

fn clip(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(n - 1).collect::<String>())
    }
}

/// A Block Kit message: header, text, the fields (up to 10), the context
/// line, an *Open* button for the link; `text` is the notification fallback.
pub fn slack_payload(s: &Slack, ev: &Event) -> Value {
    let head = ev.head();
    let mut blocks = vec![json!({ "type": "header", "text": { "type": "plain_text", "text": clip(&head, 150), "emoji": false } })];
    if !ev.text.is_empty() {
        blocks.push(json!({ "type": "section", "text": { "type": "mrkdwn", "text": clip(&ev.text, 3000) } }));
    }
    let fields: Vec<Value> = ev.fields.iter().take(10).map(|(k, v)| json!({ "type": "mrkdwn", "text": clip(&format!("*{k}*\n{v}"), 2000) })).collect();
    if !fields.is_empty() {
        blocks.push(json!({ "type": "section", "fields": fields }));
    }
    blocks.push(json!({ "type": "context", "elements": [{ "type": "mrkdwn", "text": format!("`{}` · {} · {} · {}", ev.name(), ev.severity.word(), ev.host, ev.at) }] }));
    if let Some(l) = &ev.link {
        blocks.push(json!({ "type": "actions", "elements": [{ "type": "button", "text": { "type": "plain_text", "text": "Open" }, "url": l }] }));
    }
    let mut v = json!({ "text": head, "blocks": blocks });
    if let Some(c) = &s.channel {
        v["channel"] = json!(c);
    }
    if let Some(u) = &s.username {
        v["username"] = json!(u);
    }
    if let Some(i) = &s.icon_emoji {
        v["icon_emoji"] = json!(i);
    }
    v
}

pub(crate) fn slack(s: &Slack, ev: &Event) -> Result<String, String> {
    let url = resolve(&s.url)?;
    Req::json("POST", &url, &slack_payload(s, ev)).limits(timeout(s.timeout_secs), s.retries).send().map(|a| format!("http {}", a.status))
}

// ── Teams ──────────────────────────────────────────────────────────────

/// The message a Teams workflow's "When a Teams webhook request is
/// received" trigger takes: an Adaptive Card attachment.
pub fn teams_payload(ev: &Event) -> Value {
    let facts: Vec<Value> = ev
        .fields
        .iter()
        .map(|(k, v)| json!({ "title": k, "value": v }))
        .chain([json!({ "title": "event", "value": ev.name() }), json!({ "title": "host", "value": ev.host }), json!({ "title": "at", "value": ev.at })])
        .collect();
    let style = match (ev.action, ev.severity) {
        (Action::Resolve, _) => "Good",
        (_, Severity::Info) => "Accent",
        (_, Severity::Warning) => "Warning",
        _ => "Attention",
    };
    let mut body = vec![json!({ "type": "TextBlock", "size": "Medium", "weight": "Bolder", "text": ev.head(), "wrap": true, "color": style })];
    if !ev.text.is_empty() {
        body.push(json!({ "type": "TextBlock", "text": ev.text, "wrap": true }));
    }
    body.push(json!({ "type": "FactSet", "facts": facts }));
    let mut card = json!({
        "$schema": "http://adaptivecards.io/schemas/adaptive-card.json",
        "type": "AdaptiveCard", "version": "1.4", "body": body,
    });
    if let Some(l) = &ev.link {
        card["actions"] = json!([{ "type": "Action.OpenUrl", "title": "Open", "url": l }]);
    }
    json!({ "type": "message", "attachments": [{ "contentType": "application/vnd.microsoft.card.adaptive", "contentUrl": null, "content": card }] })
}

pub(crate) fn teams(t: &Teams, ev: &Event) -> Result<String, String> {
    let url = resolve(&t.url)?;
    Req::json("POST", &url, &teams_payload(ev)).limits(timeout(t.timeout_secs), t.retries).send().map(|a| format!("http {}", a.status))
}

// ── Mattermost ─────────────────────────────────────────────────────────

/// An incoming-webhook message: the head as text, one attachment with the
/// colour, the body and the fields.
pub fn mattermost_payload(m: &Mattermost, ev: &Event) -> Value {
    let fields: Vec<Value> = ev.fields.iter().map(|(k, v)| json!({ "short": true, "title": k, "value": v })).collect();
    let mut att = json!({
        "fallback": ev.head(), "color": colour(ev), "title": ev.head(), "text": ev.text, "fields": fields,
        "footer": format!("{} · {} · {}", ev.name(), ev.host, ev.at),
    });
    if let Some(l) = &ev.link {
        att["title_link"] = json!(l);
    }
    let mut v = json!({ "text": format!("**{}**", ev.head()), "attachments": [att] });
    if let Some(c) = &m.channel {
        v["channel"] = json!(c);
    }
    if let Some(u) = &m.username {
        v["username"] = json!(u);
    }
    if let Some(i) = &m.icon_url {
        v["icon_url"] = json!(i);
    }
    v
}

pub(crate) fn mattermost(m: &Mattermost, ev: &Event) -> Result<String, String> {
    let url = resolve(&m.url)?;
    Req::json("POST", &url, &mattermost_payload(m, ev)).limits(timeout(m.timeout_secs), m.retries).send().map(|a| format!("http {}", a.status))
}

/// The older `kind = "chat"`: the flavor's own destination.
pub(crate) fn legacy(c: &Chat, ev: &Event) -> Result<String, String> {
    match c.flavor {
        Flavor::Slack => slack(&Slack { url: c.url.clone(), channel: c.channel.clone(), username: c.username.clone(), icon_emoji: None, timeout_secs: c.timeout_secs, retries: None }, ev),
        Flavor::Mattermost => mattermost(&Mattermost { url: c.url.clone(), channel: c.channel.clone(), username: c.username.clone(), icon_url: None, timeout_secs: c.timeout_secs, retries: None }, ev),
        Flavor::Teams => teams(&Teams { url: c.url.clone(), timeout_secs: c.timeout_secs, retries: None }, ev),
    }
}

/// The payload of the older `kind = "chat"` (what [`legacy`] sends).
pub fn chat_payload(c: &Chat, ev: &Event) -> Value {
    match c.flavor {
        Flavor::Slack => slack_payload(&Slack { url: String::new(), channel: c.channel.clone(), username: c.username.clone(), icon_emoji: None, timeout_secs: None, retries: None }, ev),
        Flavor::Mattermost => mattermost_payload(&Mattermost { url: String::new(), channel: c.channel.clone(), username: c.username.clone(), icon_url: None, timeout_secs: None, retries: None }, ev),
        Flavor::Teams => teams_payload(ev),
    }
}

// ── Matrix ─────────────────────────────────────────────────────────────

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// An `m.room.message` of `msgtype` `m.text`: plain body plus HTML.
pub fn matrix_payload(ev: &Event) -> Value {
    let mut html = format!("<b>{}</b>", html_escape(&ev.head()));
    if !ev.text.is_empty() {
        html.push_str(&format!("<br>{}", html_escape(&ev.text).replace('\n', "<br>")));
    }
    if !ev.fields.is_empty() {
        html.push_str("<ul>");
        for (k, v) in &ev.fields {
            html.push_str(&format!("<li><b>{}</b>: {}</li>", html_escape(k), html_escape(v)));
        }
        html.push_str("</ul>");
    }
    html.push_str(&format!("<small>{} · {} · {}</small>", html_escape(&ev.name()), html_escape(&ev.host), html_escape(&ev.at)));
    if let Some(l) = &ev.link {
        html.push_str(&format!(" <a href=\"{}\">Open</a>", html_escape(l)));
    }
    json!({ "msgtype": "m.text", "body": format!("{}\n{}", ev.head(), ev.body()), "format": "org.matrix.custom.html", "formatted_body": html })
}

pub(crate) fn matrix(m: &Matrix, ev: &Event) -> Result<String, String> {
    let hs = resolve(&m.homeserver)?;
    let token = resolve(&m.access_token)?;
    let auth = format!("Bearer {token}");
    let t = timeout(m.timeout_secs);
    let room = if m.room.starts_with('#') {
        let alias_url = join(&hs, &format!("_matrix/client/v3/directory/room/{}", pct(&m.room)));
        let mut a = Req::json("GET", &alias_url, &Value::Null).limits(t, m.retries).header("Authorization", &auth);
        a.body.clear();
        let got = a.send().map_err(|e| format!("room alias {}: {e}", m.room))?;
        let v: Value = serde_json::from_str(&got.body).map_err(|e| format!("room alias {}: {e}", m.room))?;
        v["room_id"].as_str().map(str::to_string).ok_or_else(|| format!("room alias {}: no room_id in the answer", m.room))?
    } else {
        m.room.clone()
    };
    // the transaction id makes a retried PUT one message
    let txn = format!("ao-{}", chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default());
    let url = join(&hs, &format!("_matrix/client/v3/rooms/{}/send/m.room.message/{txn}", pct(&room)));
    let got = Req::json("PUT", &url, &matrix_payload(ev)).limits(t, m.retries).header("Authorization", &auth).send()?;
    let id: Value = serde_json::from_str(&got.body).unwrap_or_default();
    Ok(format!("http {} {}", got.status, id["event_id"].as_str().unwrap_or_default()).trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::channels::{send, Channel};
    use crate::testkit::Mock;
    use std::collections::BTreeMap;

    fn ev() -> Event {
        Event::new("wfen", "run.failed", Severity::Error, "run r1 failed").text("step b exited 3").field("run", "r1").field("card", "nightly").link("https://ao/runs/r1")
    }

    #[test]
    fn a_webhook_posts_the_event_signed_and_with_its_token() {
        let m = Mock::ok();
        std::env::set_var("AO_NOTIFY_TEST_TOKEN", "tok");
        std::env::set_var("AO_NOTIFY_TEST_HMAC", "shh");
        let c = Channel::Webhook(Webhook { url: m.url("/hook"), token: Some("env:AO_NOTIFY_TEST_TOKEN".into()), hmac_secret: Some("env:AO_NOTIFY_TEST_HMAC".into()), headers: BTreeMap::new(), timeout_secs: Some(5), retries: Some(0) });
        assert_eq!(send(&c, &ev()).unwrap(), "http 200");
        let g = m.last();
        assert_eq!(g.header("authorization"), Some("Bearer tok"));
        let ts = g.header("x-ao-timestamp").unwrap().to_string();
        assert_eq!(g.header("x-ao-signature").unwrap(), signature("shh", &ts, &g.body), "the receiver can check it");
        let v = g.json();
        assert_eq!((v["event"].as_str(), v["fields"]["run"].as_str(), v["dedup_key"].as_str()), (Some("wfen.run.failed"), Some("r1"), Some("wfen.run:r1")));
    }

    #[test]
    fn slack_gets_block_kit() {
        let m = Mock::ok();
        let c = Channel::Slack(Slack { url: m.url("/services/T/B/x"), channel: Some("#ops".into()), username: Some("AO".into()), icon_emoji: None, timeout_secs: Some(5), retries: None });
        send(&c, &ev()).unwrap();
        let v = m.last().json();
        assert_eq!(v["text"], "[ERROR] run r1 failed");
        assert_eq!(v["blocks"][0]["type"], "header");
        assert_eq!(v["blocks"][2]["fields"][1]["text"], "*run*\nr1");
        assert_eq!(v["blocks"][4]["elements"][0]["url"], "https://ao/runs/r1");
        assert_eq!((v["channel"].as_str(), v["username"].as_str()), (Some("#ops"), Some("AO")));
    }

    #[test]
    fn teams_gets_an_adaptive_card_message() {
        let m = Mock::start(vec![(202, String::new())]);
        let c = Channel::Teams(Teams { url: m.url("/workflows/x/triggers/manual/paths/invoke?sig=s"), timeout_secs: Some(5), retries: None });
        assert_eq!(send(&c, &ev()).unwrap(), "http 202");
        let g = m.last();
        assert!(g.path.contains("sig=s"));
        let v = g.json();
        assert_eq!(v["type"], "message");
        assert_eq!(v["attachments"][0]["contentType"], "application/vnd.microsoft.card.adaptive");
        let card = &v["attachments"][0]["content"];
        assert_eq!((card["type"].as_str(), card["version"].as_str()), (Some("AdaptiveCard"), Some("1.4")));
        assert!(card["body"][2]["facts"].as_array().unwrap().iter().any(|f| f["title"] == "run" && f["value"] == "r1"));
        assert_eq!(card["actions"][0]["type"], "Action.OpenUrl");
    }

    #[test]
    fn mattermost_gets_an_attachment_and_the_old_chat_form_still_works() {
        let m = Mock::ok();
        let c = Channel::Mattermost(Mattermost { url: m.url("/hooks/x"), channel: Some("town-square".into()), username: None, icon_url: None, timeout_secs: Some(5), retries: None });
        send(&c, &ev()).unwrap();
        let v = m.last().json();
        assert_eq!(v["attachments"][0]["color"], "#e01e5a");
        assert_eq!(v["attachments"][0]["fields"][1]["title"], "run");
        assert_eq!(v["channel"], "town-square");
        let old = Chat { flavor: Flavor::Slack, url: "x".into(), username: Some("AO".into()), channel: None, timeout_secs: None };
        assert_eq!(chat_payload(&old, &ev())["username"], "AO");
    }

    #[test]
    fn matrix_resolves_an_alias_and_puts_a_room_message() {
        let m = Mock::start(vec![(200, r#"{"room_id":"!abc:example.org"}"#.into()), (200, r#"{"event_id":"$e1"}"#.into())]);
        std::env::set_var("AO_NOTIFY_TEST_MX", "syt_x");
        let c = Channel::Matrix(Matrix { homeserver: m.base(), room: "#ops:example.org".into(), access_token: "env:AO_NOTIFY_TEST_MX".into(), timeout_secs: Some(5), retries: None });
        assert_eq!(send(&c, &ev()).unwrap(), "http 200 $e1");
        let r = m.requests();
        assert_eq!((r[0].method.as_str(), r[0].path.as_str()), ("GET", "/_matrix/client/v3/directory/room/%23ops%3Aexample.org"));
        assert_eq!(r[1].method, "PUT");
        assert!(r[1].path.starts_with("/_matrix/client/v3/rooms/%21abc%3Aexample.org/send/m.room.message/ao-"), "{}", r[1].path);
        assert_eq!(r[1].header("authorization"), Some("Bearer syt_x"));
        let v = r[1].json();
        assert_eq!((v["msgtype"].as_str(), v["format"].as_str()), (Some("m.text"), Some("org.matrix.custom.html")));
        assert!(v["formatted_body"].as_str().unwrap().contains("<li><b>run</b>: r1</li>"));
    }
}
