//! WHO IS ON DUTY, AND WHO NEXT WHEN NOBODY ANSWERS — the notifier's own
//! on-call model (gap N24): rotas, the people with their channels, and
//! escalation policies of levels.
//!
//! ```toml
//! [person.alice]
//! channels = ["sms-alice", "mail-alice"]
//! [person.bob]
//! channels = ["sms-bob"]
//!
//! [rota.ops]
//! timezone = "Europe/Berlin"
//! members = ["alice", "bob"]     # in turn
//! turn = "week"                  # week | day
//! handover = "09:00"             # local time of the hand-over
//! start = "2026-12-07"           # the first member's first turn begins then
//! [[rota.ops.override]]          # a stand-in for a while (local times)
//! member = "carol"
//! from = "2026-12-24T00:00"
//! to = "2026-12-27T00:00"
//!
//! [escalation.ops]
//! levels = [
//!   { rota = "ops", after = "0m" },
//!   { rota = "ops-second", after = "15m" },
//!   { channels = ["mail-lead"], after = "30m" },
//! ]
//! ```
//!
//! A route names a policy (`escalation = "ops"`): the event goes to its
//! level 0 at once — the person on duty in that level's rota, at the time
//! it is sent — and a NOTICE is kept open in the state. `aoex ntfr escalate
//! notices` (on a schedule, every minute) sends a notice nobody has
//! acknowledged to the next level once that level's `after` has passed
//! since the notice opened. An acknowledgement (`aoex ntfr acknowledge
//! notice`, an `….acknowledged` event of the same dedup key, or one read
//! back from PagerDuty, Opsgenie or Alertmanager by `aoex ntfr sync
//! acknowledgements`) stops it; the resolution closes it and is sent to
//! every level that was told.

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate, NaiveDateTime, NaiveTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::routes::duration_secs;
use crate::Config;

/// A person the rotas name: the channels that reach them.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Person {
    #[serde(default)]
    pub channels: Vec<String>,
    /// the contact rules by urgency and delay ([`crate::contact`])
    #[serde(default, rename = "rule")]
    pub rules: Vec<crate::contact::Rule>,
    /// the quiet hours ([`crate::contact`])
    #[serde(default)]
    pub quiet: Option<crate::contact::Quiet>,
}

/// `week | day`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Turn {
    #[default]
    Week,
    Day,
}

impl Turn {
    pub fn secs(self) -> i64 {
        match self {
            Turn::Week => 7 * 86_400,
            Turn::Day => 86_400,
        }
    }
    pub fn word(self) -> &'static str {
        match self {
            Turn::Week => "week",
            Turn::Day => "day",
        }
    }
}

/// A stand-in for a while.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Override {
    pub member: String,
    /// local time `YYYY-MM-DDTHH:MM`
    pub from: String,
    pub to: String,
}

/// A rota: the members in turn.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rota {
    pub timezone: String,
    pub members: Vec<String>,
    #[serde(default)]
    pub turn: Turn,
    /// `HH:MM`, local
    #[serde(default = "default_handover")]
    pub handover: String,
    /// `YYYY-MM-DD`: the first member's first turn begins at the hand-over of this day
    pub start: String,
    #[serde(default, rename = "override")]
    pub overrides: Vec<Override>,
}

fn default_handover() -> String {
    "09:00".into()
}

fn local(s: &str) -> Result<NaiveDateTime, String> {
    NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M").map_err(|_| format!("`{s}`: a local time YYYY-MM-DDTHH:MM"))
}

impl Rota {
    pub fn tz(&self) -> Result<chrono_tz::Tz, String> {
        self.timezone.parse().map_err(|_| format!("timezone `{}`: an IANA name (Europe/Berlin)", self.timezone))
    }
    fn anchor(&self) -> Result<NaiveDateTime, String> {
        let d = NaiveDate::parse_from_str(&self.start, "%Y-%m-%d").map_err(|_| format!("start `{}`: YYYY-MM-DD", self.start))?;
        let t = NaiveTime::parse_from_str(&self.handover, "%H:%M").map_err(|_| format!("handover `{}`: HH:MM", self.handover))?;
        Ok(d.and_time(t))
    }

    /// What is wrong with it (`people`: the persons the file has).
    pub fn problems(&self, people: &BTreeMap<String, Person>) -> Vec<String> {
        let mut out = Vec::new();
        if let Err(e) = self.tz() {
            out.push(e);
        }
        if let Err(e) = self.anchor() {
            out.push(e);
        }
        if self.members.is_empty() {
            out.push("names no members".into());
        }
        for m in self.members.iter().chain(self.overrides.iter().map(|o| &o.member)) {
            if !people.contains_key(m) {
                out.push(format!("no person `{m}` ([person.{m}])"));
            }
        }
        for o in &self.overrides {
            match (local(&o.from), local(&o.to)) {
                (Ok(f), Ok(t)) if f >= t => out.push(format!("override {}: from {} is not before to {}", o.member, o.from, o.to)),
                (Ok(_), Ok(_)) => {}
                (f, t) => out.extend([f.err(), t.err()].into_iter().flatten().map(|e| format!("override {}: {e}", o.member))),
            }
        }
        out
    }

    /// Who is on duty at `at`, and why: `(member, "override until …" | "turn since …")`.
    pub fn on_duty(&self, at: DateTime<Utc>) -> Result<(String, String), String> {
        let tz = self.tz()?;
        let now = at.with_timezone(&tz).naive_local();
        for o in &self.overrides {
            let (f, t) = (local(&o.from)?, local(&o.to)?);
            if f <= now && now < t {
                return Ok((o.member.clone(), format!("override until {}", o.to)));
            }
        }
        if self.members.is_empty() {
            return Err("the rota names no members".into());
        }
        let anchor = self.anchor()?;
        // wall-clock turns: a hand-over stays at its local time across a
        // daylight-saving change
        let turns = (now - anchor).num_seconds().div_euclid(self.turn.secs());
        let i = turns.rem_euclid(self.members.len() as i64) as usize;
        let since = anchor + chrono::Duration::seconds(turns * self.turn.secs());
        Ok((self.members[i].clone(), format!("turn since {}", since.format("%Y-%m-%dT%H:%M"))))
    }
}

/// One level of an escalation policy: a rota's person on duty, or channels.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Level {
    /// how long after the notice opened this level is told (`0m` = at once)
    #[serde(default = "zero")]
    pub after: String,
    #[serde(default)]
    pub rota: Option<String>,
    #[serde(default)]
    pub channels: Vec<String>,
}

fn zero() -> String {
    "0m".into()
}

/// An escalation policy.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Escalation {
    pub levels: Vec<Level>,
}

impl Escalation {
    pub fn problems(&self, cfg: &Config) -> Vec<String> {
        let mut out = Vec::new();
        if self.levels.is_empty() {
            out.push("names no levels".into());
        }
        let mut last = -1i64;
        for (i, l) in self.levels.iter().enumerate() {
            match duration_secs(&l.after) {
                Ok(s) if s < last => out.push(format!("level {i}: after {} comes before level {}'s", l.after, i.saturating_sub(1))),
                Ok(s) => last = s,
                Err(e) => out.push(format!("level {i}: {}", e.replace("throttle", "after"))),
            }
            if l.rota.is_none() && l.channels.is_empty() {
                out.push(format!("level {i}: names neither a rota nor channels"));
            }
            if let Some(r) = &l.rota {
                if !cfg.rota.contains_key(r) {
                    out.push(format!("level {i}: no rota `{r}`"));
                }
            }
            for c in &l.channels {
                if !cfg.channel.contains_key(c) {
                    out.push(format!("level {i}: no channel `{c}`"));
                }
            }
        }
        out
    }
}

/// Who a level reaches at `at`: the person (a rota's) and the channels.
pub fn targets(cfg: &Config, l: &Level, at: DateTime<Utc>, sev: crate::Severity) -> Result<(Option<String>, Vec<String>), String> {
    let mut chans = l.channels.clone();
    let mut person = None;
    if let Some(r) = &l.rota {
        let rota = cfg.rota.get(r).ok_or_else(|| format!("no rota `{r}`"))?;
        let (who, _) = rota.on_duty(at)?;
        let p = cfg.person.get(&who).ok_or_else(|| format!("rota {r}: no person `{who}`"))?;
        // the person's own rules: by urgency, not in the quiet hours
        for c in &crate::contact::now_channels(p, sev, at).unwrap_or_default() {
            if !chans.contains(c) {
                chans.push(c.clone());
            }
        }
        person = Some(who);
    }
    Ok((person, chans))
}

/// The severity of a notice's event.
fn sev_of(n: &Notice) -> crate::Severity {
    n.event["severity"].as_str().and_then(|x| crate::Severity::parse(x).ok()).unwrap_or_default()
}

/// AN OPEN NOTICE: a notification under an escalation policy, until it is
/// resolved.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Notice {
    pub policy: String,
    pub dedup_key: String,
    /// the route that opened it
    pub route: String,
    /// the event as sent ([`crate::Event::to_json`]) and its label fields
    pub event: Value,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub labels: Vec<String>,
    /// unix seconds
    pub opened: i64,
    /// the levels told: level → when, whom
    #[serde(default)]
    pub told: BTreeMap<usize, Told>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acked: Option<Ack>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved: Option<i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Told {
    pub at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub person: Option<String>,
    pub channels: Vec<String>,
    /// the person's delayed contact rules told since (their index)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub followups: Vec<usize>,
    /// Nobody was reached (every channel failed, the rota names nobody, the
    /// program died while it sent): the level is told again at every tick
    /// until somebody is, and the next one still comes at its own time.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unreached: bool,
}

/// Who acknowledged, when, through what (`cli`, `event`, `pagerduty:<channel>` …).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Ack {
    pub by: String,
    pub at: i64,
    pub via: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub comment: String,
}

impl Notice {
    /// The highest level told.
    pub fn level(&self) -> usize {
        self.told.keys().next_back().copied().unwrap_or(0)
    }
    pub fn open(&self) -> bool {
        self.resolved.is_none()
    }
    /// The next level due at `now` (`after` passed since it opened), when
    /// nobody acknowledged and it is not resolved.
    pub fn due(&self, policy: &Escalation, now: i64) -> Option<usize> {
        if self.acked.is_some() || !self.open() {
            return None;
        }
        let next = self.told.keys().next_back().map_or(0, |l| l + 1);
        let l = policy.levels.get(next)?;
        let after = duration_secs(&l.after).ok()?;
        (now - self.opened >= after).then_some(next)
    }
    /// Every channel told so far (the resolution goes to them).
    pub fn told_channels(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for t in self.told.values() {
            for c in &t.channels {
                if !out.contains(c) {
                    out.push(c.clone());
                }
            }
        }
        out
    }
}

/// The key a notice is kept under.
pub fn notice_key(policy: &str, dedup: &str) -> String {
    format!("{policy}|{dedup}")
}

/// One line of `escalate notices`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EscRow {
    pub policy: String,
    pub dedup_key: String,
    pub level: usize,
    pub person: Option<String>,
    pub channels: Vec<String>,
    /// escalated · would escalate · error
    pub action: String,
    pub detail: String,
}

/// THE ESCALATION TICK: every open notice nobody acknowledged whose next
/// level is due at `now` is sent to that level (`dry_run`: shown, nothing
/// sent or kept). One tick at a time has the turn of a notice's key and
/// claims the level before it sends, so two ticks never tell a level twice.
pub fn escalate(cfg: &Config, state_path: &std::path::Path, now: DateTime<Utc>, dry_run: bool) -> Vec<EscRow> {
    let t = now.timestamp();
    let seen = crate::State::read(state_path);
    let mut rows = Vec::new();
    for (k, n) in &seen.notices {
        let picked = pick(cfg, k, &mut n.clone(), now, true);
        if dry_run || picked.is_empty() {
            rows.extend(picked.into_iter().map(|p| p.row));
            continue;
        }
        let _turn = crate::state::turn(state_path, &n.dedup_key);
        // as it stands now that it is this tick's turn: another may have told it
        let ((picked, before), _) = crate::state::with(state_path, t, |st| {
            let mut picked = Vec::new();
            if let Some(n) = st.notices.get_mut(k) {
                picked = pick(cfg, k, n, now, false);
                st.dirty |= !picked.is_empty();
            }
            (picked, st.clone())
        });
        for Picked { mut row, followup } in picked {
            if row.action == "error" || row.channels.is_empty() {
                rows.push(row);
                continue;
            }
            let Ok(ev) = crate::Event::from_json(&n.event, &n.labels) else {
                row.action = "error".into();
                row.detail = "the kept event does not read back".into();
                rows.push(row);
                continue;
            };
            let mut local = before.clone();
            let ev = crate::acklink::stamp(cfg, &ev, row.person.as_deref(), t);
            let ds = cfg.deliver_with(&ev, &row.channels, &mut local);
            row.detail = ds.iter().map(|d| if d.ok { format!("{} ok", d.channel) } else { format!("{} FAILED ({})", d.channel, d.detail) }).collect::<Vec<_>>().join(", ");
            let mut recs = Vec::new();
            for d in &ds {
                let mut r = crate::log::Record::of(&ev, d, None, now);
                r.escalation = Some(row.policy.clone());
                r.level = Some(row.level);
                r.person = row.person.clone();
                recs.push(r);
            }
            let reached = ds.iter().any(|d| d.ok);
            let _ = crate::state::with(state_path, t, |st| {
                st.bring(&before, &local);
                st.account(&ds, t);
                if let Some(told) = st.notices.get_mut(k).and_then(|n| n.told.get_mut(&row.level)) {
                    match followup {
                        None => told.unreached = !reached,
                        // told again at the next tick
                        Some(i) if !reached => told.followups.retain(|x| *x != i),
                        Some(_) => {}
                    }
                    st.dirty = true;
                }
            });
            if let Err(e) = crate::log::append(&crate::log::dir_of(state_path), &recs) {
                eprintln!("delivery log: {e}");
            }
            rows.push(row);
        }
    }
    rows
}

struct Picked {
    row: EscRow,
    /// the person's delayed rule it is, not the level itself
    followup: Option<usize>,
}

/// What a notice has to say at `now`: its next level, or the last one again
/// when it reached nobody, and the person's delayed rules. Each is claimed
/// in `n`, a level as one that has reached nobody yet.
fn pick(cfg: &Config, k: &str, n: &mut Notice, now: DateTime<Utc>, dry_run: bool) -> Vec<Picked> {
    let mut out = Vec::new();
    if n.acked.is_some() || !n.open() {
        return out;
    }
    let t = now.timestamp();
    let mut row = EscRow { policy: n.policy.clone(), dedup_key: n.dedup_key.clone(), level: n.level(), person: None, channels: Vec::new(), action: "error".into(), detail: String::new() };
    match cfg.escalation.get(&n.policy) {
        None => {
            row.detail = format!("{k}: no escalation policy `{}` in the configuration (renamed or removed): nobody more is told until it is there, or the notice is acknowledged", n.policy);
            out.push(Picked { row, followup: None });
        }
        Some(policy) => {
            let next = n.due(policy, t);
            let again = n.told.iter().next_back().filter(|(_, told)| told.unreached).map(|(l, _)| *l);
            if let Some(level) = next.or(again).filter(|l| *l < policy.levels.len()) {
                row.level = level;
                let mut told = Told { at: n.told.get(&level).map_or(t, |x| x.at), unreached: true, followups: n.told.get(&level).map(|x| x.followups.clone()).unwrap_or_default(), ..Default::default() };
                match targets(cfg, &policy.levels[level], now, sev_of(n)) {
                    Ok((who, chans)) => {
                        row.person = who.clone();
                        row.channels = chans.clone();
                        row.action = if dry_run { "would escalate".into() } else if next.is_none() { "told again".into() } else { "escalated".into() };
                        // nobody is to be told now (quiet hours, delayed rules only)
                        told.unreached = !chans.is_empty();
                        (told.person, told.channels) = (who, chans);
                    }
                    Err(e) => row.detail = format!("{k}: {e}"),
                }
                n.told.insert(level, told);
                out.push(Picked { row, followup: None });
            }
        }
    }
    // THE PERSON'S DELAYED CONTACT RULES: told once their time has passed
    // since the level reached the person, while nobody acknowledged
    let sev = sev_of(n);
    for (level, told) in n.told.iter_mut() {
        let Some(p) = told.person.as_ref().and_then(|w| cfg.person.get(w)) else { continue };
        for (i, after, chans) in crate::contact::later(p, sev) {
            if t < told.at + after || told.followups.contains(&i) {
                continue;
            }
            told.followups.push(i);
            let row = EscRow { policy: n.policy.clone(), dedup_key: n.dedup_key.clone(), level: *level, person: told.person.clone(), channels: chans, action: if dry_run { "would follow up".into() } else { "followed up".into() }, detail: String::new() };
            out.push(Picked { row, followup: Some(i) });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> Config {
        Config::parse(
            r#"
[channel.sms-alice]
kind = "webhook"
url = "http://127.0.0.1:1/a"
[channel.sms-bob]
kind = "webhook"
url = "http://127.0.0.1:1/b"
[channel.sms-carol]
kind = "webhook"
url = "http://127.0.0.1:1/c"
[channel.mail-lead]
kind = "webhook"
url = "http://127.0.0.1:1/l"
[person.alice]
channels = ["sms-alice"]
[person.bob]
channels = ["sms-bob"]
[person.carol]
channels = ["sms-carol"]
[rota.ops]
timezone = "Europe/Berlin"
members = ["alice", "bob"]
turn = "week"
handover = "09:00"
start = "2026-12-07"
[[rota.ops.override]]
member = "carol"
from = "2026-12-24T00:00"
to = "2026-12-27T00:00"
[escalation.ops]
levels = [ { rota = "ops", after = "0m" }, { channels = ["mail-lead"], after = "15m" } ]
"#,
        )
        .unwrap()
    }

    fn at(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
    }

    // tests: show on-call
    #[test]
    fn the_person_on_duty_follows_the_turns_the_handover_time_and_the_overrides() {
        let c = cfg();
        let r = &c.rota["ops"];
        // Mon 2026-12-07 09:00 Berlin = 08:00 UTC: alice's first week
        assert_eq!(r.on_duty(at("2026-12-07T08:00:00Z")).unwrap().0, "alice");
        assert_eq!(r.on_duty(at("2026-12-14T07:59:00Z")).unwrap().0, "alice", "until the hand-over");
        assert_eq!(r.on_duty(at("2026-12-14T08:00:00Z")).unwrap().0, "bob");
        assert_eq!(r.on_duty(at("2026-12-21T08:00:00Z")).unwrap().0, "alice");
        // before the start the turns run backwards
        assert_eq!(r.on_duty(at("2026-12-01T12:00:00Z")).unwrap().0, "bob");
        let (who, why) = r.on_duty(at("2026-12-25T12:00:00Z")).unwrap();
        assert_eq!((who.as_str(), why.as_str()), ("carol", "override until 2026-12-27T00:00"));
        // the summer time change keeps 09:00 local: 2027-03-29 is a Monday
        // after the change (CEST, UTC+2): 09:00 local = 07:00 UTC
        let (w0, _) = r.on_duty(at("2027-03-29T06:59:00Z")).unwrap();
        let (w1, _) = r.on_duty(at("2027-03-29T07:00:00Z")).unwrap();
        assert_ne!(w0, w1, "the hand-over is at 09:00 local");
    }

    // tests: show on-call, escalate notices
    #[test]
    fn a_level_reaches_the_person_on_duty_and_a_notice_is_due_after_its_wait() {
        let c = cfg();
        let p = &c.escalation["ops"];
        let (who, ch) = targets(&c, &p.levels[0], at("2026-12-15T10:00:00Z"), crate::Severity::Critical).unwrap();
        assert_eq!((who.as_deref(), ch), (Some("bob"), vec!["sms-bob".to_string()]));
        let mut n = Notice { policy: "ops".into(), dedup_key: "k".into(), opened: 1000, ..Default::default() };
        assert_eq!(n.due(p, 1000), Some(0));
        n.told.insert(0, Told { at: 1000, person: Some("bob".into()), channels: vec!["sms-bob".into()], ..Default::default() });
        assert_eq!(n.due(p, 1000 + 899), None);
        assert_eq!(n.due(p, 1000 + 900), Some(1));
        n.acked = Some(Ack { by: "bob".into(), at: 1100, via: "cli".into(), comment: String::new() });
        assert_eq!(n.due(p, 5000), None, "an acknowledged notice is not escalated");
    }

    #[test]
    fn a_wrong_rota_or_policy_is_refused() {
        let e = Config::parse(
            r#"
[person.alice]
channels = []
[rota.ops]
timezone = "Mars/Base"
members = ["alice", "zed"]
start = "2026-13-01"
[escalation.x]
levels = [ { after = "5m", rota = "nope" }, { after = "1m", channels = ["none"] } ]
"#,
        )
        .unwrap_err();
        for want in ["timezone `Mars/Base`", "no person `zed`", "start `2026-13-01`", "no rota `nope`", "level 1: after 1m comes before", "no channel `none`"] {
            assert!(e.contains(want), "{want} missing in {e}");
        }
    }

    // tests: escalate notices
    #[test]
    fn the_tick_tells_the_next_level_once_when_its_wait_is_over() {
        let d = tempfile::tempdir().unwrap();
        let m = crate::testkit::Mock::ok();
        let c = Config::parse(&format!(
            "[channel.lead]\nkind = \"webhook\"\nurl = \"{}/lead\"\n[escalation.ops]\nlevels = [ {{ channels = [\"lead\"] }}, {{ channels = [\"lead\"], after = \"15m\" }} ]\n",
            m.base()
        ))
        .unwrap();
        let state = d.path().join("state.json");
        let ev = crate::Event::new("moni", "problem.opened", crate::Severity::Critical, "disk full").field("trigger", "disk").field("asset", "h1");
        let mut n = Notice { policy: "ops".into(), dedup_key: ev.dedup_key(), event: ev.to_json(), opened: at("2026-12-15T10:00:00Z").timestamp(), ..Default::default() };
        n.told.insert(0, Told { at: n.opened, channels: vec!["lead".into()], ..Default::default() });
        crate::state::with(&state, 0, |st| {
            st.notices.insert(notice_key("ops", &ev.dedup_key()), n);
            st.dirty = true;
        });
        assert!(escalate(&c, &state, at("2026-12-15T10:14:00Z"), false).is_empty());
        let dry = escalate(&c, &state, at("2026-12-15T10:15:00Z"), true);
        assert_eq!((dry.len(), dry[0].action.as_str(), dry[0].level), (1, "would escalate", 1));
        assert!(m.requests().is_empty(), "a dry run sends nothing");
        let rows = escalate(&c, &state, at("2026-12-15T10:15:00Z"), false);
        assert_eq!((rows[0].action.as_str(), rows[0].detail.as_str()), ("escalated", "lead ok"));
        let got = m.last().json();
        assert_eq!(got["event"], "moni.problem.opened");
        assert_eq!(got["dedup_key"], "moni.problem:disk/h1");
        assert!(escalate(&c, &state, at("2026-12-15T10:30:00Z"), false).is_empty(), "the last level was told");
        let log = crate::log::read(&d.path().join("deliveries"), 0).unwrap();
        assert_eq!((log.len(), log[0].level, log[0].escalation.as_deref()), (1, Some(1), Some("ops")));
    }

    /// A notice under a policy of two levels; `lead` answers as told, `boss`
    /// always.
    fn two_levels(lead: Vec<(u16, String)>, dir: &std::path::Path) -> (Config, crate::testkit::Mock, crate::testkit::Mock, std::path::PathBuf, String) {
        let (m, boss) = (crate::testkit::Mock::start(lead), crate::testkit::Mock::ok());
        let c = Config::parse(&format!(
            "[channel.lead]\nkind = \"webhook\"\nurl = \"{}\"\nretries = 0\n[channel.boss]\nkind = \"webhook\"\nurl = \"{}\"\n[escalation.ops]\nlevels = [ {{ channels = [\"lead\"] }}, {{ channels = [\"lead\"], after = \"15m\" }}, {{ channels = [\"boss\"], after = \"30m\" }} ]\n",
            m.url("/lead"),
            boss.url("/boss")
        ))
        .unwrap();
        let state = dir.join("state.json");
        let ev = crate::Event::new("moni", "problem.opened", crate::Severity::Critical, "disk full").field("trigger", "disk").field("asset", "h1");
        let mut n = Notice { policy: "ops".into(), dedup_key: ev.dedup_key(), event: ev.to_json(), opened: at("2026-12-15T10:00:00Z").timestamp(), ..Default::default() };
        n.told.insert(0, Told { at: n.opened, channels: vec!["lead".into()], ..Default::default() });
        let k = notice_key("ops", &ev.dedup_key());
        crate::state::with(&state, 0, |st| {
            st.notices.insert(k.clone(), n);
            st.dirty = true;
        });
        (c, m, boss, state, k)
    }

    // tests: escalate notices
    #[test]
    fn a_level_that_reached_nobody_is_told_again_and_the_next_one_still_comes() {
        let d = tempfile::tempdir().unwrap();
        let (c, lead, boss, state, k) = two_levels(vec![(400, "down".into()), (400, "down".into()), (200, "ok".into())], d.path());
        let tick = |m: &str| escalate(&c, &state, at(m), false).into_iter().map(|r| (r.level, r.action)).collect::<Vec<_>>();
        assert_eq!(tick("2026-12-15T10:15:00Z"), [(1, "escalated".to_string())]);
        assert!(crate::State::read(&state).notices[&k].told[&1].unreached);
        assert_eq!(tick("2026-12-15T10:16:00Z"), [(1, "told again".to_string())]);
        assert_eq!(tick("2026-12-15T10:17:00Z"), [(1, "told again".to_string())]);
        assert!(tick("2026-12-15T10:18:00Z").is_empty(), "somebody has it now");
        assert_eq!(lead.requests().len(), 3);
        assert_eq!(tick("2026-12-15T10:30:00Z"), [(2, "escalated".to_string())]);
        assert_eq!(boss.requests().len(), 1);
    }

    // tests: escalate notices
    #[test]
    fn a_notice_whose_policy_is_gone_is_said() {
        let d = tempfile::tempdir().unwrap();
        let (mut c, _lead, _boss, state, _) = two_levels(vec![(200, "ok".into())], d.path());
        let p = c.escalation.remove("ops").unwrap();
        c.escalation.insert("operations".into(), p);
        let rows = escalate(&c, &state, at("2026-12-15T10:15:00Z"), false);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].action, "error");
        assert!(rows[0].detail.contains("no escalation policy `ops`"), "{}", rows[0].detail);
    }

    // tests: escalate notices
    #[test]
    fn two_ticks_at_once_tell_a_level_once() {
        let d = tempfile::tempdir().unwrap();
        let (c, lead, _boss, state, _) = two_levels(vec![(200, "ok".into())], d.path());
        std::thread::scope(|s| {
            for _ in 0..6 {
                s.spawn(|| escalate(&c, &state, at("2026-12-15T10:15:00Z"), false));
            }
        });
        assert_eq!(lead.requests().len(), 1);
    }

    // tests: escalate notices
    #[test]
    fn a_level_that_opens_an_incident_keeps_it_to_be_closed() {
        let d = tempfile::tempdir().unwrap();
        let (mut c, _lead, _boss, state, _) = two_levels(vec![(200, "ok".into())], d.path());
        let pd = crate::testkit::Mock::ok();
        let more = Config::parse(&format!("[channel.lead]\nkind = \"pagerduty\"\nrouting_key = \"env:PATH\"\nurl = \"{}\"\n", pd.url("/pd"))).unwrap();
        c.channel.insert("lead".into(), more.channel["lead"].clone());
        assert_eq!(escalate(&c, &state, at("2026-12-15T10:15:00Z"), false)[0].detail, "lead ok");
        assert!(crate::State::read(&state).open_of("lead", "moni.problem:disk/h1").is_some());
    }
}
