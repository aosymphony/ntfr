//! DIGESTS AND GROUPS: a route that gathers the events of a window into one
//! message instead of sending each.
//!
//! ```toml
//! [[route]]
//! name = "night-digest"
//! events = ["run.failed", "sla.warning"]
//! channels = ["ops-mail"]
//! digest = "15m"                   # every event of 15 minutes in one message
//!
//! [[route]]
//! name = "by-asset"
//! events = ["moni.problem.*"]
//! channels = ["ops-chat"]
//! group_by = ["asset"]             # the events of one asset in one message
//! group_wait = "1m"                # gathered for a minute (default 30s)
//! ```
//!
//! A gathered event waits in the notifier's state (`digests`); `aoex ntfr
//! deliver digests` (scheduled every minute, as `escalate notices`) sends
//! every digest whose window is over as ONE message to the route's
//! channels: the title says how many events and of which group, the text
//! lists them (time, severity, event, title), the severity is the highest
//! of them. A group's message carries the group's fields; a resolution is
//! gathered like a trigger (the line says `resolved`). A route with
//! `digest` or `group_by` sends nothing at once; its silences, time window
//! and throttle are judged when the event arrives.
//!
//! A route with `mail_every = "1h"` mails the first news of a cause at once
//! and gathers what follows about the same cause within the hour; that mail
//! starts the cause's next hour.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::routes::{duration_secs, Route};
use crate::state::State;
use crate::{Action, Config, Delivery, Event, Severity};

/// One event in a digest.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub at: String,
    pub event: String,
    pub severity: Severity,
    pub action: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub subject: String,
}

/// A digest that is gathering.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Digest {
    pub route: String,
    /// the group's fields and values (`asset=h1`); empty for a digest
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub group: Vec<(String, String)>,
    pub channels: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template: Option<String>,
    /// unix seconds of its first event, and when it is due
    pub first: i64,
    pub due: i64,
    pub items: Vec<Item>,
    /// the cause whose further mail this is ([`mail_now`]), its key in the
    /// state's `mailed`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<String>,
    /// what the other channels got already, for the ones that failed
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub left: bool,
}

/// What was mailed of one cause: when last, and whether its end is still owed.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Mailed {
    /// unix seconds
    pub at: i64,
    pub open: bool,
}

/// MAY `ev` BE MAILED NOW by the route `label`? `Err` says why not: it is
/// below the route's `mail_min_severity`, it ends something nobody was mailed
/// about, or the cause had its mail within `mail_every` and this one waits
/// for the end of that window.
pub fn mail_now(st: &mut State, label: &str, r: &Route, mail: &[String], ev: &Event, now: DateTime<Utc>) -> Result<(), String> {
    let cause = format!("{label}|{}", ev.dedup_key());
    let (now_s, resolve) = (now.timestamp(), ev.action == Action::Resolve);
    let before = st.mailed.get(&cause).cloned();
    if resolve && !before.as_ref().is_some_and(|m| m.open) {
        return Err("no mail: nobody was mailed that it began".into());
    }
    if let Some(min) = r.mail_min_severity.filter(|m| !resolve && ev.severity < *m) {
        return Err(format!("no mail below {}", min.word()));
    }
    // a mail in the future: the clock was set back
    let due = before.as_ref().filter(|m| m.at <= now_s).map_or(now_s, |m| m.at + r.mail_secs().unwrap_or(0));
    st.dirty = true;
    if due <= now_s {
        st.mailed.insert(cause, Mailed { at: now_s, open: !resolve });
        return Ok(());
    }
    st.mailed.insert(cause.clone(), Mailed { at: before.map_or(now_s, |m| m.at), open: !resolve });
    let d = st.digests.entry(cause.clone()).or_insert_with(|| Digest { route: label.into(), channels: mail.to_vec(), template: r.template.clone(), first: now_s, due, cause: Some(cause), ..Default::default() });
    d.items.push(item(ev));
    let when = DateTime::from_timestamp(d.due, 0).map(|t| t.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)).unwrap_or_default();
    Err(format!("its mail waits, one per cause and {} (due {when})", r.mail_every.as_deref().unwrap_or("window")))
}

fn item(ev: &Event) -> Item {
    Item { at: ev.at.clone(), event: ev.name(), severity: ev.severity, action: ev.action.word().into(), title: ev.title.clone(), subject: ev.subject() }
}

/// At most this many events in one digest (the newer are counted, not listed).
const MAX_ITEMS: usize = 200;

/// The group window when `group_by` names no `group_wait`.
pub const GROUP_WAIT: &str = "30s";

/// Does the route gather?
pub fn gathers(r: &Route) -> bool {
    r.digest.is_some() || !r.group_by.is_empty()
}

/// The window of a gathering route, in seconds.
pub fn window_secs(r: &Route) -> Result<i64, String> {
    match (&r.digest, r.group_by.is_empty()) {
        (Some(d), _) => duration_secs(d).map_err(|e| e.replace("throttle", "digest")),
        (None, false) => duration_secs(r.group_wait.as_deref().unwrap_or(GROUP_WAIT)).map_err(|e| e.replace("throttle", "group_wait")),
        (None, true) => Ok(0),
    }
}

/// Gather `ev` into the route's digest (`label` its name in the state):
/// what the decision says.
pub fn gather(st: &mut State, label: &str, r: &Route, channels: &[String], ev: &Event, now: DateTime<Utc>) -> String {
    let w = window_secs(r).unwrap_or(60);
    let group: Vec<(String, String)> = r.group_by.iter().map(|f| (f.clone(), ev.fields.get(f).cloned().unwrap_or_default())).collect();
    let key = if group.is_empty() { label.to_string() } else { format!("{label}|{}", group.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(",")) };
    let d = st.digests.entry(key.clone()).or_insert_with(|| Digest { route: label.into(), group, channels: channels.to_vec(), template: r.template.clone(), first: now.timestamp(), due: now.timestamp() + w, items: Vec::new(), ..Default::default() });
    for c in channels {
        if !d.channels.contains(c) {
            d.channels.push(c.clone());
        }
    }
    d.items.push(item(ev));
    let (n, due) = (d.items.len(), d.due);
    st.dirty = true;
    let when = DateTime::from_timestamp(due, 0).map(|t| t.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)).unwrap_or_default();
    format!("gathered into {} ({n} so far, due {when})", if r.group_by.is_empty() { "its digest".to_string() } else { format!("group {key}") })
}

impl Digest {
    /// The one message of the digest.
    pub fn event(&self) -> Event {
        let n = self.items.len();
        let sev = self.items.iter().map(|i| i.severity).max().unwrap_or_default();
        let of = if self.group.is_empty() { String::new() } else { format!(" for {}", self.group.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(", ")) };
        let title = match (&self.cause, self.items.last()) {
            // what a reader wants to know is how it stands now
            (Some(_), Some(last)) => format!("{n} more message{}: {}", if n == 1 { "" } else { "s" }, last.title),
            _ => format!("{n} event{}{of} (route {})", if n == 1 { "" } else { "s" }, self.route),
        };
        let mut text = String::new();
        for i in self.items.iter().take(MAX_ITEMS) {
            let resolved = if i.action == Action::Resolve.word() { " resolved" } else { "" };
            text.push_str(&format!("{} {:<8} {}{} — {}\n", i.at, i.severity.word(), i.event, resolved, i.title));
        }
        if n > MAX_ITEMS {
            text.push_str(&format!("… and {} more\n", n - MAX_ITEMS));
        }
        let mut ev = Event::new("ntfr", if self.group.is_empty() { "digest.sent" } else { "group.sent" }, sev, &title).text(&text).field("route", &self.route).field("events", &n.to_string());
        for (k, v) in &self.group {
            ev = ev.field(k, v);
        }
        // two groups that began in one second are two matters
        let group: String = self.group.iter().map(|(k, v)| format!(":{k}={v}")).collect();
        ev.dedup(&format!("ntfr.digest:{}{group}:{}", self.route, self.first))
    }
}

/// One digest sent (or due, in a dry run).
#[derive(Debug, Clone, Serialize)]
pub struct Sent {
    pub key: String,
    pub route: String,
    pub events: usize,
    pub channels: Vec<String>,
    pub ok: bool,
    pub detail: String,
}

/// Between a digest's key and the channels it is still missing in.
const LEFT: &str = "|left:";

/// Send every digest whose window is over; a dry run only says which are due.
/// What was sent leaves the digest, what came in while it was sent stays for
/// the next one; the channels whose delivery failed keep theirs and are tried
/// again. One run at a time has the turn of a digest.
pub fn deliver_due(cfg: &Config, st_path: &std::path::Path, now: DateTime<Utc>, dry_run: bool) -> Vec<Sent> {
    let now_s = now.timestamp();
    // a window that began in the future: the clock was set back
    let is_due = |d: &Digest| d.due <= now_s || d.first > now_s;
    let seen = State::read(st_path);
    let mut out = Vec::new();
    for (k, d) in seen.digests.iter().filter(|(_, d)| is_due(d)) {
        if dry_run {
            out.push(Sent { key: k.clone(), route: d.route.clone(), events: d.items.len(), channels: d.channels.clone(), ok: true, detail: format!("due: {}", d.event().title) });
            continue;
        }
        let _turn = crate::state::turn(st_path, k);
        // as it stands now that it is this run's turn: another may have sent it
        let (before, _) = crate::state::with(st_path, now_s, |st| st.clone());
        let Some(d) = before.digests.get(k).filter(|d| is_due(d)) else { continue };
        let ev = d.event();
        let mut local = before.clone();
        // a person's channel (`mail to anna`) gets its address now
        let mut of = crate::routes::Dispatch::default();
        let mut direct = d.channels.clone();
        let (cfg, addresses) = crate::routes::Effective::with_layers(cfg, Vec::new(), st_path.to_path_buf()).with_people(&mut direct, &mut of);
        let mut ds: Vec<Delivery> = of.deliveries;
        ds.extend(cfg.deliver_templated(&ev, &direct, &mut local, d.template.as_deref()));
        for x in &mut ds {
            if let Some((account, a)) = addresses.get(&x.channel) {
                x.detail = crate::routes::hide(&x.detail, a, account);
            }
        }
        let failed: Vec<String> = ds.iter().filter(|x| !x.ok).map(|x| x.channel.clone()).collect();
        let detail = ds.iter().map(|x| format!("{} {}", x.channel, if x.ok { "ok".to_string() } else { format!("FAILED {}", x.detail) })).chain(of.problems).collect::<Vec<_>>().join("; ");
        let recs: Vec<crate::log::Record> = ds.iter().map(|x| crate::log::Record::of(&ev, x, Some(&d.route), now)).collect();
        if let Err(e) = crate::log::append(&crate::log::dir_of(st_path), &recs) {
            eprintln!("delivery log: {e}");
        }
        crate::state::with(st_path, now_s, |st| {
            st.bring(&before, &local);
            settle(st, k, d, &failed, now_s);
        });
        out.push(Sent { key: k.clone(), route: d.route.clone(), events: d.items.len(), channels: d.channels.clone(), ok: failed.is_empty(), detail });
    }
    out
}

/// What the state keeps after the digest `sent` went out under `k` and
/// `failed` did not take it.
fn settle(st: &mut State, k: &str, sent: &Digest, failed: &[String], now: i64) {
    let all_failed = !failed.is_empty() && sent.channels.iter().all(|c| failed.contains(c));
    if all_failed {
        return;
    }
    st.dirty = true;
    if let Some(mut d) = st.digests.remove(k) {
        let n = sent.items.len().min(d.items.len());
        d.items.drain(..n);
        if !d.items.is_empty() {
            // gathered while it was sent: the next window
            d.due = now + (sent.due - sent.first).max(0);
            d.first = now;
            st.digests.insert(k.to_string(), d);
        }
    }
    if !failed.is_empty() {
        let base = k.split_once(LEFT).map_or(k, |(b, _)| b);
        let d = st.digests.entry(format!("{base}{LEFT}{}", failed.join(","))).or_insert_with(|| Digest { channels: failed.to_vec(), items: Vec::new(), left: true, ..sent.clone() });
        d.items.extend(sent.items.iter().cloned());
    }
    // this was the cause's mail of the hour
    if let Some(m) = sent.cause.as_ref().filter(|_| !sent.left).and_then(|c| st.mailed.get_mut(c)) {
        m.at = now;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn route(extra: &str) -> Route {
        toml::from_str(&format!("events = [\"run.failed\"]\nchannels = [\"a\"]\n{extra}")).unwrap()
    }

    // tests: deliver digests
    #[test]
    fn a_digest_gathers_a_window_and_a_group_gathers_per_label() {
        let now = DateTime::parse_from_rfc3339("2026-12-23T10:00:00Z").unwrap().with_timezone(&Utc);
        let mut st = State::default();
        let r = route("digest = \"15m\"");
        let ev = |run: &str, sev: Severity| Event::new("wfen", "run.failed", sev, &format!("{run} failed")).field("run", run);
        let a = gather(&mut st, "night", &r, &["a".into()], &ev("r1", Severity::Warning), now);
        assert!(a.starts_with("gathered into its digest (1 so far, due 2026-12-23T10:15:00Z"), "{a}");
        gather(&mut st, "night", &r, &["a".into()], &ev("r2", Severity::Critical), now);
        let d = &st.digests["night"];
        let e = d.event();
        assert_eq!((e.title.as_str(), e.severity, e.text.lines().count()), ("2 events (route night)", Severity::Critical, 2));
        let g = route("group_by = [\"asset\"]");
        assert_eq!(window_secs(&g).unwrap(), 30);
        gather(&mut st, "by-asset", &g, &["a".into()], &ev("r3", Severity::Error).field("asset", "h1"), now);
        gather(&mut st, "by-asset", &g, &["a".into()], &ev("r4", Severity::Error).field("asset", "h2"), now);
        gather(&mut st, "by-asset", &g, &["a".into()], &ev("r5", Severity::Error).field("asset", "h1"), now);
        let h1 = &st.digests["by-asset|asset=h1"];
        assert_eq!((h1.items.len(), h1.event().title.as_str(), h1.event().fields.get("asset").map(String::as_str)), (2, "2 events for asset=h1 (route by-asset)", Some("h1")));
        assert!(window_secs(&route("digest = \"soon\"")).unwrap_err().contains("digest `soon`"));
    }

    // tests: deliver digests
    #[test]
    fn deliver_digests_sends_the_due_ones_once_and_keeps_the_failed() {
        let d = tempfile::tempdir().unwrap();
        let st_path = d.path().join("state.json");
        let m = crate::testkit::Mock::ok();
        let cfg = Config::parse(&format!("[channel.a]\nkind = \"webhook\"\nurl = \"{}\"\nretries = 0\n[channel.dead]\nkind = \"webhook\"\nurl = \"http://127.0.0.1:1/x\"\nretries = 0\n", m.url("/a"))).unwrap();
        let now = DateTime::parse_from_rfc3339("2026-12-23T10:00:00Z").unwrap().with_timezone(&Utc);
        let r = route("digest = \"5m\"");
        crate::state::with(&st_path, now.timestamp(), |st| {
            gather(st, "night", &r, &["a".into()], &Event::new("wfen", "run.failed", Severity::Error, "r1 failed"), now);
            gather(st, "dead", &r, &["dead".into()], &Event::new("wfen", "run.failed", Severity::Error, "r2 failed"), now);
        });
        assert!(deliver_due(&cfg, &st_path, now, false).is_empty(), "not due yet");
        let later = now + chrono::Duration::minutes(5);
        let dry = deliver_due(&cfg, &st_path, later, true);
        assert_eq!(dry.len(), 2);
        assert_eq!(State::read(&st_path).digests.len(), 2, "a dry run keeps them");
        let sent = deliver_due(&cfg, &st_path, later, false);
        assert_eq!(sent.iter().map(|s| (s.route.as_str(), s.ok)).collect::<Vec<_>>(), [("dead", false), ("night", true)]);
        assert_eq!(State::read(&st_path).digests.keys().collect::<Vec<_>>(), ["dead"], "the failed one is kept");
        assert!(m.requests().iter().any(|g| g.body.contains("1 event (route night)")));
    }

    /// What waits for a cause's hour is one mail when it is over, and that
    /// mail begins the next hour.
    #[test]
    fn the_rest_of_a_causes_hour_is_one_mail_and_starts_the_next_hour() {
        let d = tempfile::tempdir().unwrap();
        let st_path = d.path().join("state.json");
        let m = crate::testkit::Mock::ok();
        let cfg = Config::parse(&format!("[channel.a]\nkind = \"webhook\"\nurl = \"{}\"\nretries = 0\n", m.url("/a"))).unwrap();
        let now = DateTime::parse_from_rfc3339("2026-12-23T10:00:00Z").unwrap().with_timezone(&Utc);
        let r = route("mail_every = \"1h\"");
        let ev = |t: &str| Event::new("hlth", "admission.fail", Severity::Critical, t).dedup("k");
        let try_at = |t: &str, min: i64| crate::state::with(&st_path, now.timestamp(), |st| mail_now(st, "adm", &r, &["a".into()], &ev(t), now + chrono::Duration::minutes(min))).0;
        assert!(try_at("first", 0).is_ok());
        assert!(try_at("second", 5).unwrap_err().contains("due 2026-12-23T11:00:00Z"));
        assert!(try_at("third", 50).is_err());
        assert!(deliver_due(&cfg, &st_path, now + chrono::Duration::minutes(59), false).is_empty());
        assert_eq!(deliver_due(&cfg, &st_path, now + chrono::Duration::minutes(61), false).len(), 1);
        assert_eq!(m.requests().len(), 1);
        assert!(m.requests()[0].body.contains("2 more messages: third"), "{}", m.requests()[0].body);
        assert!(try_at("fourth", 90).unwrap_err().contains("due 2026-12-23T12:01:00Z"), "the mail of 11:01 counts");
        assert!(try_at("fifth", 125).is_ok());
        assert!(route("mail_every = \"soon\"").mail_secs().unwrap_err().contains("mail_every `soon`"));
    }

    /// Two channels, one takes nothing; an event comes in while the digest is
    /// being sent; two runs at once.
    #[test]
    fn a_digest_loses_nothing_and_tells_nobody_twice() {
        let d = tempfile::tempdir().unwrap();
        let st_path = d.path().join("state.json");
        let now = DateTime::parse_from_rfc3339("2026-12-23T10:00:00Z").unwrap().with_timezone(&Utc);
        let r = route("digest = \"5m\"");
        let ev = |t: &str| Event::new("wfen", "run.failed", Severity::Error, t);
        let gather_one = |t: &str| {
            crate::state::with(&st_path, now.timestamp(), |st| gather(st, "night", &r, &["a".into(), "b".into()], &ev(t), now));
        };
        gather_one("r1 failed");
        // `a` answers only after another event was gathered
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let (asked, go) = std::sync::mpsc::channel::<()>();
        let (answer, wait) = std::sync::mpsc::channel::<()>();
        std::thread::spawn(move || {
            use std::io::{Read, Write};
            for mut s in l.incoming().flatten() {
                let _ = s.read(&mut [0u8; 8192]);
                let _ = asked.send(());
                let _ = wait.recv();
                let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            }
        });
        let cfg = |b: &str| Config::parse(&format!("[channel.a]\nkind = \"webhook\"\nurl = \"http://{addr}/a\"\nretries = 0\n[channel.b]\nkind = \"webhook\"\nurl = \"{b}\"\nretries = 0\n")).unwrap();
        let dead = cfg("http://127.0.0.1:1/b");
        let later = now + chrono::Duration::minutes(5);
        std::thread::scope(|s| {
            let one = s.spawn(|| deliver_due(&dead, &st_path, later, false));
            go.recv().unwrap();
            gather_one("r2 failed");
            // a second run while the first one sends
            let two = s.spawn(|| deliver_due(&dead, &st_path, later, false));
            answer.send(()).unwrap();
            let sent = one.join().unwrap();
            assert_eq!((sent.len(), sent[0].events, sent[0].ok), (1, 1, false), "b has not got it");
            let again = two.join().unwrap();
            assert!(again.iter().all(|s| !s.channels.contains(&"a".to_string())), "a got it already: {again:?}");
        });
        let st = State::read(&st_path);
        let left: Vec<(&str, Vec<&str>)> = st.digests.iter().map(|(k, d)| (k.as_str(), d.items.iter().map(|i| i.title.as_str()).collect())).collect();
        assert_eq!(left, [("night", vec!["r2 failed"]), ("night|left:b", vec!["r1 failed"])]);
        // b is back: what it missed, and only there
        let b = crate::testkit::Mock::ok();
        let sent = deliver_due(&cfg(&b.url("/b")), &st_path, later, false);
        assert_eq!(sent.iter().map(|s| (s.channels.clone(), s.ok)).collect::<Vec<_>>(), [(vec!["b".to_string()], true)]);
        assert_eq!(State::read(&st_path).digests.keys().collect::<Vec<_>>(), ["night"]);
    }

    #[test]
    fn two_groups_of_one_second_are_two_matters() {
        let now = DateTime::parse_from_rfc3339("2026-12-23T10:00:00Z").unwrap().with_timezone(&Utc);
        let mut st = State::default();
        let r = route("group_by = [\"asset\"]");
        for a in ["h1", "h2"] {
            gather(&mut st, "by", &r, &["a".into()], &Event::new("wfen", "run.failed", Severity::Error, "x").field("asset", a), now);
        }
        let keys: std::collections::BTreeSet<String> = st.digests.values().map(|d| d.event().dedup_key()).collect();
        assert_eq!(keys.len(), 2, "{keys:?}");
    }
}
