//! PERSONAL NOTIFICATION RULES: how each person wants to be told — the
//! contact methods by urgency, each after a delay, and quiet hours.
//!
//! ```toml
//! [person.alice]
//! channels = ["alice-mail"]                    # without rules: every one, at once
//!
//! [[person.alice.rule]]                        # with rules: these instead
//! channels = ["alice-push"]
//! min_severity = "warning"                     # from this severity on
//! [[person.alice.rule]]
//! channels = ["alice-sms"]
//! min_severity = "critical"
//! after = "5m"                                 # 5 minutes later, while nobody acknowledged
//!
//! [person.alice.quiet]                         # quiet hours: below critical not at all
//! from = "22:00"
//! to = "07:00"
//! timezone = "Europe/Berlin"
//! min_severity = "critical"
//! ```
//!
//! Rules may also be kept by command, by the person (`aoex ntfr add
//! contact-rule`, `remove contact-rule`, `list contact-rules`, `set
//! quiet-hours`, `unset quiet-hours`): beside the notifier's state
//! (`$AO_DATA/state/ntfr/contact-rules.json`), read with the configuration —
//! a person's kept rules stand beside the file's, kept quiet hours replace
//! the file's.
//!
//! When a rota's escalation level tells the person on duty: the rules
//! whose `min_severity` the event reaches and that have no `after` give the
//! channels told at once; a rule with `after` is told by `aoex ntfr escalate
//! notices` once that time has passed since the level was told, unless the
//! notice was acknowledged or resolved. In the person's quiet hours an event
//! below the quiet `min_severity` (default critical) is not sent to the
//! person at all (`show on-call` and the dispatch say so).

use std::path::{Path, PathBuf};

use chrono::{DateTime, Timelike, Utc};
use serde::{Deserialize, Serialize};

use crate::routes::duration_secs;
use crate::{Config, Severity};

/// One contact rule.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    /// a kept rule's id (`cr-<n>`); empty for the file's
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub id: String,
    /// a kept rule's person
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub person: String,
    pub channels: Vec<String>,
    #[serde(default)]
    pub min_severity: Severity,
    /// told this long after the level, while nobody acknowledged (`5m`)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub by: String,
}

/// A person's quiet hours.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Quiet {
    /// local `HH:MM`
    pub from: String,
    pub to: String,
    /// IANA (default UTC)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timezone: Option<String>,
    /// what still comes through (default critical)
    #[serde(default = "critical")]
    pub min_severity: Severity,
}

fn critical() -> Severity {
    Severity::Critical
}

fn hm(s: &str) -> Result<u32, String> {
    let (h, m) = s.split_once(':').ok_or_else(|| format!("`{s}`: HH:MM"))?;
    let (h, m): (u32, u32) = (h.parse().map_err(|_| format!("`{s}`: HH:MM"))?, m.parse().map_err(|_| format!("`{s}`: HH:MM"))?);
    if h > 23 || m > 59 {
        return Err(format!("`{s}`: HH:MM"));
    }
    Ok(h * 60 + m)
}

impl Quiet {
    pub fn problems(&self) -> Vec<String> {
        let mut out: Vec<String> = [hm(&self.from).err(), hm(&self.to).err()].into_iter().flatten().collect();
        if let Some(t) = &self.timezone {
            if t.parse::<chrono_tz::Tz>().is_err() {
                out.push(format!("timezone `{t}`: an IANA name (Europe/Berlin)"));
            }
        }
        out
    }
    /// Is `at` inside the quiet hours (a span over midnight wraps)?
    pub fn covers(&self, at: DateTime<Utc>) -> bool {
        let (Ok(f), Ok(t)) = (hm(&self.from), hm(&self.to)) else { return false };
        let tz: chrono_tz::Tz = self.timezone.as_deref().and_then(|z| z.parse().ok()).unwrap_or(chrono_tz::UTC);
        let l = at.with_timezone(&tz);
        let m = l.hour() * 60 + l.minute();
        if f <= t {
            f <= m && m < t
        } else {
            m >= f || m < t
        }
    }
    /// Does it hold back an event of `sev` at `at`?
    pub fn holds(&self, sev: Severity, at: DateTime<Utc>) -> bool {
        sev < self.min_severity && self.covers(at)
    }
}

impl Rule {
    pub fn after_secs(&self) -> i64 {
        self.after.as_deref().and_then(|a| duration_secs(a).ok()).unwrap_or(0)
    }
    pub fn problems(&self, cfg: &Config) -> Vec<String> {
        let mut out: Vec<String> = self.channels.iter().filter(|c| !cfg.channel.contains_key(*c)).map(|c| format!("no channel `{c}`")).collect();
        if self.channels.is_empty() {
            out.push("a rule names its channels".into());
        }
        if let Some(a) = &self.after {
            if let Err(e) = duration_secs(a) {
                out.push(e.replace("throttle", "after"));
            }
        }
        out
    }
}

/// The channels the person gets AT ONCE for an event of `sev` at `at`, and
/// why none, when none.
pub fn now_channels(p: &crate::rota::Person, sev: Severity, at: DateTime<Utc>) -> Result<Vec<String>, String> {
    if p.quiet.as_ref().is_some_and(|q| q.holds(sev, at)) {
        return Err("in the person's quiet hours".into());
    }
    if p.rules.is_empty() {
        return Ok(p.channels.clone());
    }
    let mut out: Vec<String> = Vec::new();
    for r in p.rules.iter().filter(|r| sev >= r.min_severity && r.after_secs() == 0) {
        for c in &r.channels {
            if !out.contains(c) {
                out.push(c.clone());
            }
        }
    }
    Ok(out)
}

/// The person's delayed rules for `sev`: (index, after seconds, channels).
pub fn later(p: &crate::rota::Person, sev: Severity) -> Vec<(usize, i64, Vec<String>)> {
    p.rules.iter().enumerate().filter(|(_, r)| sev >= r.min_severity && r.after_secs() > 0).map(|(i, r)| (i, r.after_secs(), r.channels.clone())).collect()
}

// ── kept by command ────────────────────────────────────────────────────

/// What the people keep by command.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Kept {
    #[serde(default)]
    pub rules: Vec<Rule>,
    /// person → quiet hours
    #[serde(default)]
    pub quiet: std::collections::BTreeMap<String, Quiet>,
}

pub fn path() -> PathBuf {
    crate::state::path().with_file_name("contact-rules.json")
}

pub fn load(p: &Path) -> Result<Kept, String> {
    match std::fs::read(p) {
        Ok(b) => serde_json::from_slice(&b).map_err(|e| format!("{}: {e}", p.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Kept::default()),
        Err(e) => Err(format!("{}: {e}", p.display())),
    }
}

/// Change the file under its lock; a dry run changes a copy.
pub fn change<T>(p: &Path, dry_run: bool, f: impl FnOnce(&mut Kept) -> Result<T, String>) -> Result<T, String> {
    if dry_run {
        return f(&mut load(p)?);
    }
    let say = |e: std::io::Error| format!("{}: {e}", p.display());
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(say)?;
    }
    let lock = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(p.with_extension("json.lock")).map_err(say)?;
    lock.lock().map_err(say)?;
    let mut k = load(p)?;
    let out = f(&mut k)?;
    let tmp = p.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(&k).map_err(|e| e.to_string())?).map_err(say)?;
    std::fs::rename(&tmp, p).map_err(say)?;
    Ok(out)
}

/// Add a rule for a person of the configuration; it gets `cr-<n>`.
pub fn add_rule(cfg: &Config, k: &mut Kept, mut r: Rule) -> Result<Rule, String> {
    if !cfg.person.contains_key(&r.person) {
        return Err(format!("--person {}: no person `{0}` in the configuration", r.person));
    }
    let wrong = r.problems(cfg);
    if !wrong.is_empty() {
        return Err(wrong.join("; "));
    }
    let n = k.rules.iter().filter_map(|x| x.id.strip_prefix("cr-")?.parse::<u64>().ok()).max().unwrap_or(0) + 1;
    r.id = format!("cr-{n}");
    k.rules.push(r.clone());
    Ok(r)
}

pub fn remove_rule(k: &mut Kept, id: &str) -> Result<Rule, String> {
    let i = k.rules.iter().position(|r| r.id == id).ok_or_else(|| format!("--id {id}: no such contact rule (`aoex ntfr list contact-rules`; one written in the configuration is removed there)"))?;
    Ok(k.rules.remove(i))
}

/// The kept rules and quiet hours merged into the configuration's people.
pub fn apply(cfg: &mut Config) {
    if cfg.person.is_empty() {
        return;
    }
    match load(&path()) {
        Ok(k) => merge(cfg, &k),
        Err(e) => eprintln!("the kept contact rules are not in force: {e}"),
    }
}

pub fn merge(cfg: &mut Config, k: &Kept) {
    for r in &k.rules {
        if let Some(p) = cfg.person.get_mut(&r.person) {
            p.rules.push(r.clone());
        }
    }
    for (name, q) in &k.quiet {
        if let Some(p) = cfg.person.get_mut(name) {
            p.quiet = Some(q.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> Config {
        Config::parse("[channel.mail]\nkind = \"webhook\"\nurl = \"http://127.0.0.1:1/m\"\n[channel.push]\nkind = \"webhook\"\nurl = \"http://127.0.0.1:1/p\"\n[channel.sms]\nkind = \"webhook\"\nurl = \"http://127.0.0.1:1/s\"\n[person.alice]\nchannels = [\"mail\"]\n[[person.alice.rule]]\nchannels = [\"push\"]\nmin_severity = \"warning\"\n[[person.alice.rule]]\nchannels = [\"sms\"]\nmin_severity = \"critical\"\nafter = \"5m\"\n[person.alice.quiet]\nfrom = \"22:00\"\nto = \"07:00\"\ntimezone = \"Europe/Berlin\"\n[person.bob]\nchannels = [\"mail\"]\n").unwrap()
    }
    fn at(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
    }

    // tests: add contact-rule, add quiet-hours
    #[test]
    fn a_persons_rules_choose_by_urgency_and_quiet_hours_hold_back_the_rest() {
        let c = cfg();
        let (a, b) = (&c.person["alice"], &c.person["bob"]);
        let day = at("2026-12-23T10:00:00Z");
        assert_eq!(now_channels(a, Severity::Error, day).unwrap(), ["push"]);
        assert!(now_channels(a, Severity::Info, day).unwrap().is_empty(), "below every rule");
        assert_eq!(now_channels(b, Severity::Info, day).unwrap(), ["mail"], "no rules: the channels");
        assert_eq!(later(a, Severity::Critical), [(1, 300, vec!["sms".to_string()])]);
        assert!(later(a, Severity::Error).is_empty());
        // 23:30 in Berlin: quiet
        let night = at("2026-12-23T22:30:00Z");
        assert!(now_channels(a, Severity::Error, night).unwrap_err().contains("quiet hours"));
        assert_eq!(now_channels(a, Severity::Critical, night).unwrap(), ["push"], "critical comes through");
        assert!(now_channels(a, Severity::Error, at("2026-12-24T06:30:00Z")).is_ok(), "07:30 in Berlin");
        let e = Config::parse("[channel.m]\nkind = \"webhook\"\nurl = \"http://127.0.0.1:1\"\n[person.x]\n[[person.x.rule]]\nchannels = [\"nope\"]\nafter = \"soon\"\n[person.x.quiet]\nfrom = \"25:00\"\nto = \"07:00\"\n").unwrap_err();
        assert!(e.contains("no channel `nope`") && e.contains("after `soon`") && e.contains("`25:00`"), "{e}");
    }

    // tests: add contact-rule, remove contact-rule, list contact-rules, remove quiet-hours
    #[test]
    fn kept_rules_stand_beside_the_files_and_are_taken_out_by_id() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("contact-rules.json");
        let c = cfg();
        let r = change(&p, false, |k| add_rule(&c, k, Rule { person: "bob".into(), channels: vec!["sms".into()], min_severity: Severity::Critical, ..Default::default() })).unwrap();
        assert_eq!(r.id, "cr-1");
        assert!(change(&p, false, |k| add_rule(&c, k, Rule { person: "zed".into(), channels: vec!["sms".into()], ..Default::default() })).unwrap_err().contains("no person `zed`"));
        assert!(change(&p, true, |k| add_rule(&c, k, Rule { person: "bob".into(), channels: vec!["sms".into()], ..Default::default() })).is_ok());
        assert_eq!(load(&p).unwrap().rules.len(), 1, "a dry run keeps nothing");
        change(&p, false, |k| {
            k.quiet.insert("bob".into(), Quiet { from: "20:00".into(), to: "08:00".into(), timezone: None, min_severity: Severity::Critical });
            Ok(())
        })
        .unwrap();
        let mut m = cfg();
        merge(&mut m, &load(&p).unwrap());
        assert_eq!(now_channels(&m.person["bob"], Severity::Critical, at("2026-12-23T10:00:00Z")).unwrap(), ["sms"]);
        assert!(now_channels(&m.person["bob"], Severity::Error, at("2026-12-23T21:00:00Z")).is_err());
        assert_eq!(change(&p, false, |k| remove_rule(k, "cr-1")).unwrap().person, "bob");
        assert!(change(&p, false, |k| remove_rule(k, "cr-1")).is_err());
    }
}
