//! What the notifier remembers between two calls (each `aoex ntfr
//! send` is its own process): when a route last sent a key (THROTTLING) and
//! the alerts a stateful destination holds open (the ticket a
//! resolution resolves, the severity an Alertmanager alert opened with).
//!
//! `AO_NOTIFY_STATE` names the file, else `$AO_DATA/state/ntfr/notify-state.json`
//! (the fleet's state root). It is written only when a route throttles or a
//! stateful destination is used; a lock file next to it serialises writers.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::Severity;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Open {
    pub severity: Severity,
    /// the far end's id (an icsf incident `INC-7`)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// unix seconds
    pub at: i64,
    /// What the open alert holds (a correlated group's members, `trigger/asset`):
    /// it ends when the last of them resolves.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub members: Vec<String>,
    /// What a ticketing system calls it (a ServiceNow `INC0010001` or
    /// `Alert0010001`) and the state it stands in there — read back by
    /// `sync tickets`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_state: Option<String>,
    /// The record's id in the far end's second table (a ServiceNow alert's
    /// sys_id, which Event Management creates from the event).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_id: Option<String>,
    /// What `sync tickets` applied to the AO problem already (`acknowledged`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub synced: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct State {
    /// `<route>|<throttle key>` → unix seconds of the last message sent
    #[serde(default)]
    pub sent: BTreeMap<String, i64>,
    /// `<channel>|<dedup key>` → the open alert
    #[serde(default)]
    pub open: BTreeMap<String, Open>,
    /// channel → its failures in a row (a channel that delivers again leaves)
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub failing: BTreeMap<String, Failing>,
    /// `<policy>|<dedup key>` → the notice under an escalation policy
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub notices: BTreeMap<String, crate::rota::Notice>,
    /// a message's id → where it is still missing (empty: it arrived everywhere)
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub messages: BTreeMap<String, Told>,
    /// dedup key → an open alert inhibition reads ([`crate::silence`])
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub active: BTreeMap<String, crate::silence::Active>,
    /// `<route>[|<group>]` → the digest it gathers ([`crate::digest`])
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub digests: BTreeMap<String, crate::digest::Digest>,
    /// `<route>|<dedup key>` → what was mailed of the cause ([`crate::digest::mail_now`])
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub mailed: BTreeMap<String, crate::digest::Mailed>,
    #[serde(skip)]
    pub dirty: bool,
    /// where the state file lies, when it was read from one
    #[serde(skip)]
    pub dir: Option<PathBuf>,
}

/// A message sent under an id: the same id is never sent twice to a channel.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Told {
    /// unix seconds of the first attempt
    pub at: i64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub left: Vec<Left>,
}

/// What one route still has to send of a message.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Left {
    pub route: String,
    pub channels: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fallback: Vec<String>,
}

impl Left {
    pub fn of(d: &crate::routes::Decision) -> Self {
        Left { route: d.route.clone(), channels: d.channels.clone(), fallback: d.fallback.clone() }
    }
    /// The decision of the next attempt.
    pub fn decision(&self) -> crate::routes::Decision {
        crate::routes::Decision {
            route: self.route.clone(),
            file: None,
            verdict: "sent again".into(),
            channels: self.channels.clone(),
            fallback: self.fallback.clone(),
            escalation: None,
            person: None,
            escalated: Vec::new(),
        }
    }
}

/// How long a message's id is kept: longer than any family keeps an unsent one.
const MESSAGE_SECS: i64 = 86_400 * 35;

/// A channel's failures in a row.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Failing {
    /// unix seconds of the first failure of the row
    pub since: i64,
    pub count: u32,
    /// unix seconds of the last
    pub last: i64,
    /// why the last one failed
    pub detail: String,
}

/// How many failures in a row make a channel one that KEEPS FAILING
/// (`AO_NOTIFY_FAILING_AFTER`, default 3): moni's platform watch opens a
/// problem for it (`ntfr-channel-failing@<channel>`).
pub fn failing_after() -> u32 {
    std::env::var("AO_NOTIFY_FAILING_AFTER").ok().and_then(|v| v.trim().parse().ok()).filter(|n: &u32| *n > 0).unwrap_or(3)
}

/// The state file: `AO_NOTIFY_STATE`, else
/// `$AO_DATA/state/ntfr/notify-state.json`.
pub fn path() -> PathBuf {
    match std::env::var("AO_NOTIFY_STATE").ok().filter(|p| !p.is_empty()) {
        Some(p) => PathBuf::from(crate::expand(&p)),
        None => default_path(),
    }
}

/// `$AO_DATA/state/ntfr/notify-state.json`.
pub fn default_path() -> PathBuf {
    crate::roots().data().join("state").join(crate::FAMILY).join("notify-state.json")
}

/// Keep at most this many entries per map (the oldest go first).
const KEEP: usize = 5000;

impl State {
    pub fn read(p: &Path) -> Self {
        let st: State = std::fs::read(p).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        State { dir: p.parent().map(Path::to_path_buf), ..st }
    }

    pub fn open_of(&self, channel: &str, key: &str) -> Option<&Open> {
        self.open.get(&format!("{channel}|{key}"))
    }
    pub fn set_open(&mut self, channel: &str, key: &str, o: Open) {
        self.open.insert(format!("{channel}|{key}"), o);
        self.dirty = true;
    }
    pub fn close(&mut self, channel: &str, key: &str) -> Option<Open> {
        let o = self.open.remove(&format!("{channel}|{key}"));
        self.dirty |= o.is_some();
        o
    }

    /// Count the deliveries into the channels' failure rows.
    pub fn account(&mut self, ds: &[crate::Delivery], now: i64) {
        for d in ds {
            if d.ok {
                if self.failing.remove(&d.channel).is_some() {
                    self.dirty = true;
                }
            } else if d.kind != "?" && d.kind != "routes" {
                let f = self.failing.entry(d.channel.clone()).or_insert_with(|| Failing { since: now, ..Default::default() });
                f.count += 1;
                f.last = now;
                f.detail = d.detail.chars().take(300).collect();
                self.dirty = true;
            }
        }
    }

    /// Does the channel keep failing (`failing_after` failures in a row)?
    pub fn keeps_failing(&self, channel: &str) -> bool {
        self.failing.get(channel).is_some_and(|f| f.count >= failing_after())
    }

    /// Acknowledge the open notices of a dedup key (every policy); the keys
    /// acknowledged now — one already acknowledged keeps its first.
    pub fn acknowledge(&mut self, dedup: &str, by: &str, via: &str, comment: &str, now: i64) -> Vec<String> {
        let mut out = Vec::new();
        for (k, n) in self.notices.iter_mut().filter(|(_, n)| n.dedup_key == dedup && n.open() && n.acked.is_none()) {
            n.acked = Some(crate::rota::Ack { by: by.into(), at: now, via: via.into(), comment: comment.into() });
            out.push(k.clone());
        }
        self.dirty |= !out.is_empty();
        out
    }

    /// May the route send `key` at `now` (seconds), given its window? A
    /// yes records the sending.
    pub fn throttle(&mut self, route: &str, key: &str, window_secs: i64, now: i64) -> Result<(), i64> {
        let k = format!("{route}|{key}");
        if let Some(&last) = self.sent.get(&k) {
            if now - last < window_secs {
                return Err(last + window_secs - now);
            }
        }
        self.sent.insert(k, now);
        self.dirty = true;
        Ok(())
    }

    fn prune(&mut self, now: i64) {
        // a throttle older than a day can no longer hold anything back
        self.sent.retain(|_, t| now - *t < 86_400 * 7);
        while self.sent.len() > KEEP {
            let oldest = self.sent.iter().min_by_key(|(_, t)| **t).map(|(k, _)| k.clone()).unwrap_or_default();
            self.sent.remove(&oldest);
        }
        // a cause whose end was mailed, or that nobody spoke of for a month
        self.mailed.retain(|_, m| now - m.at < if m.open { MESSAGE_SECS } else { 86_400 * 7 });
        let before = self.messages.len();
        self.messages.retain(|_, m| now - m.at < MESSAGE_SECS);
        self.dirty |= before != self.messages.len();
        // a resolved notice is kept a week, to be shown
        let before = self.notices.len();
        self.notices.retain(|_, n| n.resolved.is_none_or(|r| now - r < 86_400 * 7));
        self.dirty |= before != self.notices.len();
        while self.open.len() > KEEP {
            let oldest = self.open.iter().min_by_key(|(_, o)| o.at).map(|(k, _)| k.clone()).unwrap_or_default();
            self.open.remove(&oldest);
        }
    }
}

/// Run `f` on the state of `p` under its lock, writing it back when `f`
/// changed it. Without a lock in 2 s it runs on what it read (a
/// notification is never held back by its bookkeeping).
pub fn with<T>(p: &Path, now: i64, f: impl FnOnce(&mut State) -> T) -> (T, Option<String>) {
    let lock = p.with_extension("lock");
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let mut held = false;
    for _ in 0..100 {
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&lock) {
            Ok(_) => {
                held = true;
                break;
            }
            Err(_) => {
                // a lock older than 10 s is a dead writer's
                let stale = std::fs::metadata(&lock).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|e| e > Duration::from_secs(10));
                if stale {
                    let _ = std::fs::remove_file(&lock);
                    continue;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }
    let mut st = State::read(p);
    let out = f(&mut st);
    let mut problem = None;
    if st.dirty {
        st.prune(now);
        let tmp = p.with_extension("tmp");
        let w = serde_json::to_vec_pretty(&st).map_err(|e| e.to_string()).and_then(|b| std::fs::write(&tmp, b).map_err(|e| e.to_string())).and_then(|_| std::fs::rename(&tmp, p).map_err(|e| e.to_string()));
        if let Err(e) = w {
            problem = Some(format!("notify state {}: {e}", p.display()));
        }
    }
    if held {
        let _ = std::fs::remove_file(&lock);
    }
    (out, problem)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_throttle_holds_a_key_back_for_its_window_and_survives_a_restart() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("s.json");
        let (r, e) = with(&p, 1000, |s| s.throttle("r", "wfen.run:r1", 300, 1000));
        assert!(r.is_ok() && e.is_none());
        let (r, _) = with(&p, 1100, |s| s.throttle("r", "wfen.run:r1", 300, 1100));
        assert_eq!(r, Err(200), "held back, 200 s to go");
        let (r, _) = with(&p, 1100, |s| s.throttle("r", "wfen.run:r2", 300, 1100));
        assert!(r.is_ok(), "another key is free");
        let (r, _) = with(&p, 1301, |s| s.throttle("r", "wfen.run:r1", 300, 1301));
        assert!(r.is_ok(), "the window is over");
        assert!(!p.with_extension("lock").exists());
    }

    // tests: acknowledge notice
    #[test]
    fn an_acknowledgement_marks_every_open_notice_of_its_key_once() {
        use crate::rota::{notice_key, Notice};
        let mut st = State::default();
        for (policy, key, resolved) in [("ops", "k", None), ("net", "k", None), ("old", "k", Some(5)), ("ops", "other", None)] {
            st.notices.insert(notice_key(policy, key), Notice { policy: policy.into(), dedup_key: key.into(), opened: 1, resolved, ..Default::default() });
        }
        assert!(st.acknowledge("nokey", "alice", "cli", "", 9).is_empty() && !st.dirty, "no notice has the key: nothing to keep");
        let mut got = st.acknowledge("k", "alice", "cli", "seen", 10);
        got.sort();
        let mut want = vec![notice_key("net", "k"), notice_key("ops", "k")];
        want.sort();
        assert_eq!(got, want, "every policy's open notice, not the resolved one, not another key's");
        assert!(st.dirty);
        let a = st.notices[&notice_key("ops", "k")].acked.clone().unwrap();
        assert_eq!((a.by.as_str(), a.via.as_str(), a.comment.as_str(), a.at), ("alice", "cli", "seen", 10));
        assert!(st.notices[&notice_key("ops", "other")].acked.is_none());
        assert!(st.acknowledge("k", "bob", "cli", "", 20).is_empty());
        assert_eq!(st.notices[&notice_key("ops", "k")].acked.as_ref().unwrap().by, "alice", "the first one stays");
    }

    // tests: list failing-channels
    #[test]
    fn a_channel_keeps_failing_until_a_delivery_gets_through() {
        let d = |ok: bool, detail: &str| crate::Delivery { channel: "mail".into(), kind: "smtp".into(), ok, detail: detail.into() };
        let mut st = State::default();
        for i in 1..=failing_after() {
            assert!(!st.keeps_failing("mail"), "{i} failures are not enough yet");
            st.account(&[d(false, &format!("refused {i}"))], 100 + i as i64);
        }
        assert!(st.keeps_failing("mail"));
        let f = &st.failing["mail"];
        assert_eq!((f.count, f.since, f.last, f.detail.clone()), (failing_after(), 101, 100 + failing_after() as i64, format!("refused {}", failing_after())));
        st.account(&[d(true, "250 ok")], 900);
        assert!(!st.keeps_failing("mail") && !st.failing.contains_key("mail"));
    }
}
