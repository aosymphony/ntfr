//! The webhook and the chat destinations: a generic JSON webhook (Bearer
//! token, HMAC-SHA256 signature), Splunk's HTTP Event Collector (the event
//! JSON as `event`), Slack (Block Kit), Microsoft Teams (Workflows webhook,
//! Adaptive Card), Mattermost and Rocket.Chat (attachment), Matrix
//! (client-server API room message), Google Chat (`cardsV2`), Discord
//! (embed) and Telegram (Bot API `sendMessage`, HTML).

use serde_json::{json, Value};

use crate::channels::{opt, timeout, Chat, Discord, Flavor, GoogleChat, Mattermost, Matrix, Rocketchat, Slack, SplunkHec, Teams, Telegram, Webhook, TELEGRAM_URL};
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
    // the receiver takes a message that is sent again under its id for the same one
    if let Some(id) = ev.id.as_deref().filter(|i| i.bytes().all(|b| b.is_ascii_graphic())) {
        r = r.header("Idempotency-Key", id);
    }
    r.send().map(|a| format!("http {}", a.status))
}

// ── Splunk HEC ─────────────────────────────────────────────────────────

/// The HEC endpoint: `<url>/services/collector/event`, or the URL as it is
/// when it already names the collector.
pub fn hec_url(base: &str) -> String {
    if base.contains("/services/collector") {
        base.to_string()
    } else {
        join(base, "services/collector/event")
    }
}

/// One HEC event: the time (epoch seconds) and host of the AO event, the
/// channel's source, sourcetype and index, the event JSON as `event`.
pub fn splunk_hec_payload(h: &SplunkHec, ev: &Event) -> Value {
    let mut v = json!({
        "host": ev.host,
        "source": h.source.as_deref().unwrap_or("ao"),
        "sourcetype": h.sourcetype.as_deref().unwrap_or("ao:notification"),
        "event": ev.to_json(),
    });
    if let Ok(t) = chrono::DateTime::parse_from_rfc3339(&ev.at) {
        v["time"] = json!(t.timestamp());
    }
    if let Some(i) = &h.index {
        v["index"] = json!(i);
    }
    v
}

pub(crate) fn splunk_hec(h: &SplunkHec, ev: &Event) -> Result<String, String> {
    let url = hec_url(&resolve(&h.url)?);
    let token = resolve(&h.token)?;
    let a = Req::json("POST", &url, &splunk_hec_payload(h, ev)).limits(timeout(h.timeout_secs), h.retries).header("Authorization", &format!("Splunk {token}")).send()?;
    let v: Value = serde_json::from_str(&a.body).unwrap_or_default();
    Ok(format!("http {} {}", a.status, v["text"].as_str().unwrap_or_default()).trim().to_string())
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

// ── Rocket.Chat ────────────────────────────────────────────────────────

/// An incoming-integration message: the head as text, one attachment with
/// the colour, the body and the fields.
pub fn rocketchat_payload(r: &Rocketchat, ev: &Event) -> Value {
    let fields: Vec<Value> = ev.fields.iter().map(|(k, v)| json!({ "short": true, "title": k, "value": v })).collect();
    let mut att = json!({ "title": ev.head(), "text": ev.text, "color": colour(ev), "fields": fields, "ts": ev.at });
    if let Some(l) = &ev.link {
        att["title_link"] = json!(l);
    }
    let mut v = json!({ "text": format!("*{}*", ev.head()), "attachments": [att] });
    for (k, o) in [("channel", &r.channel), ("alias", &r.alias), ("emoji", &r.emoji), ("avatar", &r.avatar)] {
        if let Some(x) = o {
            v[k] = json!(x);
        }
    }
    v
}

pub(crate) fn rocketchat(r: &Rocketchat, ev: &Event) -> Result<String, String> {
    let url = resolve(&r.url)?;
    Req::json("POST", &url, &rocketchat_payload(r, ev)).limits(timeout(r.timeout_secs), r.retries).send().map(|a| format!("http {}", a.status))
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
    // (of a message with an id also when another process sends it again)
    let txn = match &ev.id {
        Some(id) => format!("ao-{}", pct(id)),
        None => format!("ao-{}", chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default()),
    };
    let url = join(&hs, &format!("_matrix/client/v3/rooms/{}/send/m.room.message/{txn}", pct(&room)));
    let got = Req::json("PUT", &url, &matrix_payload(ev)).limits(t, m.retries).header("Authorization", &auth).send()?;
    let id: Value = serde_json::from_str(&got.body).unwrap_or_default();
    Ok(format!("http {} {}", got.status, id["event_id"].as_str().unwrap_or_default()).trim().to_string())
}

// ── Google Chat ────────────────────────────────────────────────────────

/// A `cardsV2` message: header (the head, the event and host), the text
/// with the head in the severity's colour, the fields as decorated texts,
/// an *Open* button; `text` is the notification fallback.
pub fn google_chat_payload(ev: &Event) -> Value {
    let mut widgets = vec![json!({ "textParagraph": { "text": format!("<font color=\"{}\"><b>{}</b></font>", colour(ev), html_escape(&ev.head())) } })];
    if !ev.text.is_empty() {
        widgets.push(json!({ "textParagraph": { "text": html_escape(&ev.text) } }));
    }
    widgets.extend(ev.fields.iter().map(|(k, v)| json!({ "decoratedText": { "topLabel": k, "text": html_escape(v) } })));
    if let Some(l) = &ev.link {
        widgets.push(json!({ "buttonList": { "buttons": [{ "text": "Open", "onClick": { "openLink": { "url": l } } }] } }));
    }
    json!({
        "text": ev.head(),
        "cardsV2": [{
            "cardId": "ao-notification",
            "card": { "header": { "title": clip(&ev.head(), 200), "subtitle": format!("{} · {} · {}", ev.name(), ev.host, ev.at) }, "sections": [{ "widgets": widgets }] },
        }],
    })
}

/// The URL a message goes to: with `thread`, the dedup key as `threadKey`
/// and a reply into that thread (a new one when there is none yet).
pub fn google_chat_url(url: &str, thread: bool, ev: &Event) -> String {
    if !thread {
        return url.to_string();
    }
    let sep = if url.contains('?') { '&' } else { '?' };
    format!("{url}{sep}threadKey={}&messageReplyOption=REPLY_MESSAGE_FALLBACK_TO_NEW_THREAD", pct(&ev.dedup_key()))
}

pub(crate) fn google_chat(g: &GoogleChat, ev: &Event) -> Result<String, String> {
    let url = google_chat_url(&resolve(&g.url)?, g.thread, ev);
    let a = Req::json("POST", &url, &google_chat_payload(ev)).limits(timeout(g.timeout_secs), g.retries).send()?;
    let v: Value = serde_json::from_str(&a.body).unwrap_or_default();
    Ok(format!("http {} {}", a.status, v["name"].as_str().unwrap_or_default()).trim().to_string())
}

// ── Discord ────────────────────────────────────────────────────────────

/// The colour as the number Discord takes (`0xRRGGBB`).
pub(crate) fn colour_number(ev: &Event) -> u32 {
    u32::from_str_radix(colour(ev).trim_start_matches('#'), 16).unwrap_or(0)
}

/// An execute-webhook body: the head as content, one embed (title, text,
/// up to 25 inline fields, colour, footer, timestamp); no mentions.
pub fn discord_payload(d: &Discord, ev: &Event) -> Value {
    let fields: Vec<Value> = ev.fields.iter().take(25).map(|(k, v)| json!({ "name": clip(k, 256), "value": clip(v, 1024), "inline": true })).collect();
    let mut embed = json!({
        "title": clip(&ev.head(), 256),
        "color": colour_number(ev),
        "fields": fields,
        "footer": { "text": clip(&format!("{} · {}", ev.name(), ev.host), 2048) },
        "timestamp": ev.at,
    });
    // Discord refuses an empty description
    if !ev.text.is_empty() {
        embed["description"] = json!(clip(&ev.text, 4096));
    }
    if let Some(l) = &ev.link {
        embed["url"] = json!(l);
    }
    let mut v = json!({ "content": clip(&ev.head(), 2000), "embeds": [embed], "allowed_mentions": { "parse": [] } });
    if let Some(u) = &d.username {
        v["username"] = json!(u);
    }
    if let Some(a) = &d.avatar_url {
        v["avatar_url"] = json!(a);
    }
    v
}

pub(crate) fn discord(d: &Discord, ev: &Event) -> Result<String, String> {
    let mut url = resolve(&d.url)?;
    if let Some(t) = &d.thread_id {
        url = format!("{url}{}thread_id={}", if url.contains('?') { '&' } else { '?' }, pct(t));
    }
    Req::json("POST", &url, &discord_payload(d, ev)).limits(timeout(d.timeout_secs), d.retries).send().map(|a| format!("http {}", a.status))
}

// ── Telegram ───────────────────────────────────────────────────────────

/// The message in Telegram's HTML: the head bold, the text, the fields,
/// the event line, the link (≤ 4096 characters before the markup).
pub fn telegram_text(ev: &Event) -> String {
    let mut t = format!("<b>{}</b>", html_escape(&clip(&ev.head(), 512)));
    if !ev.text.is_empty() {
        t.push_str(&format!("\n{}", html_escape(&clip(&ev.text, 2048))));
    }
    for (k, v) in ev.fields.iter().take(20) {
        t.push_str(&format!("\n<b>{}</b>: {}", html_escape(k), html_escape(&clip(v, 200))));
    }
    t.push_str(&format!("\n<i>{} · {} · {}</i>", html_escape(&ev.name()), html_escape(&ev.host), html_escape(&ev.at)));
    if let Some(l) = &ev.link {
        t.push_str(&format!("\n<a href=\"{}\">Open</a>", html_escape(l)));
    }
    t
}

/// The `sendMessage` body; an info event or a resolution comes silently.
pub fn telegram_payload(t: &Telegram, ev: &Event) -> Value {
    let chat = match &t.chat_id {
        crate::channels::ChatId::Number(n) => json!(n),
        crate::channels::ChatId::Name(s) => json!(s),
    };
    let quiet = ev.action == Action::Resolve || ev.severity == Severity::Info;
    let mut v = json!({ "chat_id": chat, "text": telegram_text(ev), "parse_mode": "HTML", "disable_web_page_preview": true, "disable_notification": quiet });
    if let Some(id) = t.message_thread_id {
        v["message_thread_id"] = json!(id);
    }
    v
}

pub(crate) fn telegram(t: &Telegram, ev: &Event) -> Result<String, String> {
    let token = resolve(&t.bot_token)?;
    let base = resolve(t.url.as_deref().unwrap_or(TELEGRAM_URL))?;
    let url = join(&base, &format!("bot{token}/sendMessage"));
    // the token is part of the URL: never in a message
    let hide = |e: String| if token.is_empty() { e } else { e.replace(&token, "<bot_token>") };
    let a = Req::json("POST", &url, &telegram_payload(t, ev)).limits(timeout(t.timeout_secs), t.retries).send().map_err(hide)?;
    let v: Value = serde_json::from_str(&a.body).unwrap_or_default();
    Ok(format!("http {} {}", a.status, v["result"]["message_id"].as_i64().map(|i| format!("message {i}")).unwrap_or_default()).trim().to_string())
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

    #[test]
    fn google_chat_gets_a_card_and_threads_by_the_dedup_key() {
        let m = Mock::start(vec![(200, r#"{"name":"spaces/S/messages/M1"}"#.into())]);
        let c = Channel::GoogleChat(GoogleChat { url: m.url("/v1/spaces/S/messages?key=k&token=t"), thread: true, timeout_secs: Some(5), retries: None });
        assert_eq!(send(&c, &ev()).unwrap(), "http 200 spaces/S/messages/M1");
        let g = m.last();
        assert_eq!(g.path, "/v1/spaces/S/messages?key=k&token=t&threadKey=wfen.run%3Ar1&messageReplyOption=REPLY_MESSAGE_FALLBACK_TO_NEW_THREAD");
        let v = g.json();
        assert_eq!(v["text"], "[ERROR] run r1 failed");
        let card = &v["cardsV2"][0]["card"];
        assert_eq!(card["header"]["title"], "[ERROR] run r1 failed");
        let w = card["sections"][0]["widgets"].as_array().unwrap();
        assert!(w[0]["textParagraph"]["text"].as_str().unwrap().starts_with("<font color=\"#e01e5a\">"));
        assert!(w.iter().any(|x| x["decoratedText"]["topLabel"] == "run" && x["decoratedText"]["text"] == "r1"));
        assert_eq!(w.last().unwrap()["buttonList"]["buttons"][0]["onClick"]["openLink"]["url"], "https://ao/runs/r1");
        assert_eq!(google_chat_url("http://h/x", false, &ev()), "http://h/x");
    }

    #[test]
    fn rocketchat_gets_an_attachment_in_the_colour() {
        let m = Mock::ok();
        let c = Channel::Rocketchat(Rocketchat { url: m.url("/hooks/id/tok"), channel: Some("#ops".into()), alias: Some("AO".into()), emoji: None, avatar: None, timeout_secs: Some(5), retries: None });
        assert_eq!(send(&c, &ev()).unwrap(), "http 200");
        let v = m.last().json();
        assert_eq!((v["channel"].as_str(), v["alias"].as_str()), (Some("#ops"), Some("AO")));
        assert!(v.get("emoji").is_none());
        assert_eq!(v["attachments"][0]["color"], "#e01e5a");
        assert_eq!(v["attachments"][0]["title_link"], "https://ao/runs/r1");
        send(&c, &ev().action(Action::Resolve)).unwrap();
        assert_eq!(m.last().json()["attachments"][0]["color"], "#2eb67d", "a resolution is green");
    }

    #[test]
    fn discord_gets_an_embed_with_the_colour_as_a_number() {
        let m = Mock::start(vec![(204, String::new())]);
        let c = Channel::Discord(Discord { url: m.url("/api/webhooks/1/tok"), username: Some("AO".into()), avatar_url: None, thread_id: Some("99".into()), timeout_secs: Some(5), retries: None });
        assert_eq!(send(&c, &ev()).unwrap(), "http 204");
        let g = m.last();
        assert_eq!(g.path, "/api/webhooks/1/tok?thread_id=99");
        let v = g.json();
        assert_eq!(v["username"], "AO");
        assert_eq!(v["allowed_mentions"]["parse"], json!([]));
        let e = &v["embeds"][0];
        assert_eq!(e["color"], 0xe01e5a);
        assert_eq!(e["description"], "step b exited 3");
        assert_eq!(e["fields"][1], json!({"name": "run", "value": "r1", "inline": true}));
        assert_eq!(e["url"], "https://ao/runs/r1");
        let bare = discord_payload(&Discord { url: String::new(), username: None, avatar_url: None, thread_id: None, timeout_secs: None, retries: None }, &Event::new("ao", "test", Severity::Info, "t"));
        assert!(bare["embeds"][0].get("description").is_none(), "no empty description");
    }

    #[test]
    fn telegram_sends_html_with_the_token_by_reference_and_never_says_it() {
        let m = Mock::start(vec![(200, r#"{"ok":true,"result":{"message_id":42}}"#.into())]);
        std::env::set_var("AO_NOTIFY_TEST_TG", "123456:ABC-def");
        let t = Telegram { bot_token: "env:AO_NOTIFY_TEST_TG".into(), chat_id: crate::channels::ChatId::Number(-1001234567890), message_thread_id: Some(7), url: Some(m.base()), timeout_secs: Some(5), retries: Some(0) };
        assert_eq!(send(&Channel::Telegram(t.clone()), &ev().text("a < b & c")).unwrap(), "http 200 message 42");
        let g = m.last();
        assert_eq!(g.path, "/bot123456:ABC-def/sendMessage");
        let v = g.json();
        assert_eq!((v["chat_id"].as_i64(), v["parse_mode"].as_str(), v["message_thread_id"].as_i64()), (Some(-1001234567890), Some("HTML"), Some(7)));
        let text = v["text"].as_str().unwrap();
        assert!(text.starts_with("<b>[ERROR] run r1 failed</b>\na &lt; b &amp; c\n"), "{text}");
        assert!(text.contains("<b>run</b>: r1") && text.contains("<a href=\"https://ao/runs/r1\">Open</a>"), "{text}");
        assert_eq!(v["disable_notification"], false);
        assert_eq!(telegram_payload(&t, &ev().action(Action::Resolve))["disable_notification"], true, "a resolution comes silently");
        let bad = Mock::start(vec![(401, r#"{"ok":false,"description":"Unauthorized"}"#.into())]);
        let e = send(&Channel::Telegram(Telegram { url: Some(bad.base()), ..t }), &ev()).unwrap_err();
        assert!(e.contains("401") && !e.contains("ABC-def"), "{e}");
    }

    #[test]
    fn splunk_hec_posts_the_event_with_a_splunk_token() {
        let m = Mock::start(vec![(200, r#"{"text":"Success","code":0}"#.into())]);
        std::env::set_var("AO_NOTIFY_TEST_HEC", "hec-tok");
        let h = SplunkHec { url: m.base(), token: "env:AO_NOTIFY_TEST_HEC".into(), index: Some("ao".into()), sourcetype: None, source: None, timeout_secs: Some(5), retries: None };
        assert_eq!(send(&Channel::SplunkHec(h), &ev()).unwrap(), "http 200 Success");
        let g = m.last();
        assert_eq!((g.path.as_str(), g.header("authorization")), ("/services/collector/event", Some("Splunk hec-tok")));
        let v = g.json();
        assert_eq!((v["index"].as_str(), v["sourcetype"].as_str(), v["source"].as_str()), (Some("ao"), Some("ao:notification"), Some("ao")));
        assert_eq!((v["event"]["event"].as_str(), v["event"]["dedup_key"].as_str()), (Some("wfen.run.failed"), Some("wfen.run:r1")));
        assert!(v["time"].is_i64());
        assert_eq!(hec_url("https://s:8088/services/collector/raw"), "https://s:8088/services/collector/raw");
    }
}
