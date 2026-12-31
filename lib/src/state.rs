//! What the notifier remembers between two calls (each `aoex ntfr
//! send` is its own process): when a route last sent a key (THROTTLING) and
//! the alerts a stateful destination holds open (the ticket a
//! resolution resolves, the severity an Alertmanager alert opened with).
//!
//! `AO_NOTIFY_STATE` names the file, else `$AO_DATA/state/ntfr/notify-state.json`
//! (the fleet's state root). It is written only when a route throttles or a
//! stateful destination is used; a lock file next to it serialises writers,
//! and is never held while another host is waited for.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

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
    /// `<route>|<dedup key>` → what the route held back and tells later ([`crate::later`])
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub later: BTreeMap<String, crate::later::Later>,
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
            begins: None,
            held: false,
            taken: Vec::new(),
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
    /// The state to look at; one that does not read is said and counts as
    /// empty.
    pub fn read(p: &Path) -> Self {
        State::load(p).unwrap_or_else(|e| {
            eprintln!("notify state {e}");
            State { dir: p.parent().map(Path::to_path_buf), ..Default::default() }
        })
    }

    /// The state of `p`: empty without a file, an error when the file does
    /// not read back.
    pub fn load(p: &Path) -> Result<Self, String> {
        let st: State = match std::fs::read(p) {
            Ok(b) => serde_json::from_slice(&b).map_err(|e| format!("{}: it does not read back: {e}", p.display()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => State::default(),
            Err(e) => return Err(format!("{}: {e}", p.display())),
        };
        Ok(State { dir: p.parent().map(Path::to_path_buf), ..st })
    }

    /// Bring in what changed from `before` to `after`: the open alerts (their
    /// members one by one, for another program may have added its own) and
    /// the acknowledgements.
    pub(crate) fn bring(&mut self, before: &State, after: &State) {
        for (k, new) in after.open.iter().filter(|(k, o)| before.open.get(*k) != Some(*o)) {
            let mut o = new.clone();
            let was = before.open.get(k).map(|o| o.members.as_slice()).unwrap_or_default();
            for m in self.open.get(k).map(|o| o.members.as_slice()).unwrap_or_default() {
                if !was.contains(m) && !o.members.contains(m) {
                    o.members.push(m.clone());
                }
            }
            self.open.insert(k.clone(), o);
            self.dirty = true;
        }
        for (k, was) in before.open.iter().filter(|(k, _)| !after.open.contains_key(*k)) {
            // opened anew in the meantime: that one stays
            if self.open.get(k).is_some_and(|o| o.at == was.at) {
                self.open.remove(k);
                self.dirty = true;
            }
        }
        for (k, n) in after.notices.iter().filter(|(_, n)| n.acked.is_some()) {
            if let Some(x) = self.notices.get_mut(k).filter(|x| x.acked.is_none() && x.opened == n.opened) {
                x.acked = n.acked.clone();
                self.dirty = true;
            }
        }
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
            // a last sending in the future: the clock was set back
            if (0..window_secs).contains(&(now - last)) {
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
        let old = |d: &crate::digest::Digest| d.left && now - d.first >= MESSAGE_SECS;
        for (k, d) in self.digests.iter().filter(|(_, d)| old(d)) {
            eprintln!("notify state: {} event(s) of {k} could not be delivered for 35 days, given up", d.items.len());
        }
        self.digests.retain(|_, d| !old(d));
        self.mailed.retain(|_, m| now - m.at < if m.open { MESSAGE_SECS } else { 86_400 * 7 });
        let before = self.messages.len();
        self.messages.retain(|_, m| now - m.at < MESSAGE_SECS);
        self.dirty |= before != self.messages.len();
        self.prune_later(now);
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

/// The lock file of `p`, open: `flock` on it holds until it is closed, and
/// a program that dies lets it go. Whoever may only read it can lock it too.
fn lock_file(p: &Path) -> std::io::Result<std::fs::File> {
    if let Some(d) = p.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(d)?;
    }
    match std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(p) {
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => std::fs::File::open(p),
        r => r,
    }
}

/// The lock of the store at `p` (`<p>.lock`), taken.
pub(crate) fn locked(p: &Path) -> std::io::Result<std::fs::File> {
    let mut l = p.as_os_str().to_owned();
    l.push(".lock");
    let f = lock_file(Path::new(&l))?;
    f.lock()?;
    Ok(f)
}

/// Replace the store at `p`, whole and on the disk.
pub(crate) fn store(p: &Path, v: &impl Serialize) -> Result<(), String> {
    let b = serde_json::to_vec_pretty(v).map_err(|e| e.to_string())?;
    // the process's umask narrows the mode
    fndn_prim::durable::atomic_write(p, &b, 0o666).map_err(|e| format!("{}: {e}", p.display()))
}

/// ONE AT A TIME FOR A CAUSE: held while the messages of one dedup key go
/// out, so a second program that brings the same message, or the same tick,
/// waits and then sees what the first one did. The keys share 64 lock files.
pub struct Turn(#[allow(dead_code)] Option<std::fs::File>);

pub fn turn(state: &Path, key: &str) -> Turn {
    // FNV-1a: the same in every program and every release
    let h = key.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    let dir = state.with_file_name("turns");
    let f = lock_file(&dir.join(format!("{:02}.lock", h % 64))).and_then(|f| f.lock().map(|_| f));
    Turn(f.ok())
}

/// Run `f` on the state of `p` under its lock, writing it back when `f`
/// changed it. NOTHING THAT WAITS FOR ANOTHER HOST belongs into `f`: see
/// [`outside`]. Where the lock cannot be had (no such folder may be made)
/// `f` runs on what was read and nothing is written: a notification is never
/// held back by its bookkeeping, and what another program wrote stays.
///
/// A file that does not read back is put aside under its own name
/// (`….unreadable-<unix time>`) and said; it is never written over.
pub fn with<T>(p: &Path, now: i64, f: impl FnOnce(&mut State) -> T) -> (T, Option<String>) {
    let mut problem = None;
    let lock = locked(p).map_err(|e| problem = Some(format!("notify state {}: not locked, nothing kept: {e}", p.display()))).ok();
    let mut writes = lock.is_some();
    let mut st = match State::load(p) {
        Ok(st) => st,
        Err(e) => {
            let mut why = e;
            if writes {
                let mut aside = p.as_os_str().to_owned();
                aside.push(format!(".unreadable-{now}"));
                match std::fs::rename(p, &aside) {
                    Ok(()) => why = format!("{why}; kept as {}, begun anew", Path::new(&aside).display()),
                    Err(e) => {
                        writes = false;
                        why = format!("{why}; not put aside ({e}), nothing kept");
                    }
                }
            }
            eprintln!("notify state {why}");
            problem = Some(format!("notify state {why}"));
            State { dir: p.parent().map(Path::to_path_buf), ..Default::default() }
        }
    };
    let out = f(&mut st);
    if st.dirty && writes {
        st.prune(now);
        if let Err(e) = store(p, &st) {
            problem = Some(format!("notify state {e}"));
        }
    }
    drop(lock);
    (out, problem)
}

/// Run `f`, which talks to other hosts, on a COPY of the state, without its
/// lock; what `f` changed is then brought into the state as it is by then.
pub fn outside<T>(p: &Path, now: i64, f: impl FnOnce(&mut State) -> T) -> (T, Option<String>) {
    let (before, first) = with(p, now, |st| st.clone());
    let mut local = before.clone();
    let out = f(&mut local);
    let second = with(p, now, |st| st.bring(&before, &local)).1;
    (out, first.or(second))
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
        // the clock was set back by a day: the key is not held back until it
        // has caught up
        let (r, _) = with(&p, 1301, |s| s.throttle("r", "wfen.run:r1", 300, 1301 - 86_400));
        assert!(r.is_ok());
    }

    /// Half a file (a full disk, a node that lost power): the open notices in
    /// it are not written over.
    #[test]
    fn a_state_that_does_not_read_is_put_aside_and_said() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("s.json");
        std::fs::write(&p, "{ \"notices\": { \"ops|k\": { \"pol").unwrap();
        let (_, problem) = with(&p, 1000, |s| s.set_open("pd", "k", Open::default()));
        let problem = problem.expect("it is said");
        assert!(problem.contains("does not read back") && problem.contains("s.json.unreadable-1000"), "{problem}");
        assert!(std::fs::read_to_string(d.path().join("s.json.unreadable-1000")).unwrap().contains("ops|k"));
        assert!(State::load(&p).unwrap().open_of("pd", "k").is_some(), "the notifier goes on");
    }

    /// A program that holds the lock for longer than ten seconds of waiting
    /// is waited for: nobody writes beside it.
    #[test]
    fn a_writer_waits_for_the_one_before_it() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("s.json");
        let (started, go) = std::sync::mpsc::channel();
        let (release, held) = std::sync::mpsc::channel::<()>();
        std::thread::scope(|s| {
            let q = p.clone();
            s.spawn(move || {
                with(&q, 1, |st| {
                    st.set_open("a", "k", Open::default());
                    started.send(()).unwrap();
                    held.recv().unwrap();
                })
            });
            go.recv().unwrap();
            // what an old writer took for a dead one's
            let q = p.clone();
            let w = s.spawn(move || with(&q, 2, |st| st.set_open("b", "k", Open::default())));
            std::thread::sleep(std::time::Duration::from_millis(2500));
            // (said only once both are over: a test that fails must not wait for ever)
            let beside = w.is_finished();
            release.send(()).unwrap();
            w.join().unwrap();
            assert!(!beside, "it writes beside the holder");
        });
        assert_eq!(State::load(&p).unwrap().open.len(), 2, "both are kept");
    }

    /// Another host is asked without the lock, and what was written in the
    /// meantime stays.
    #[test]
    fn what_talks_to_another_host_does_not_write_over_what_came_meanwhile() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("s.json");
        let open = |m: &str| Open { at: 5, members: vec![m.into()], ..Default::default() };
        with(&p, 1, |s| {
            s.set_open("pd", "group", open("disk/h1"));
            s.set_open("pd", "over", open("disk/h9"));
        });
        outside(&p, 2, |s| {
            // another program's event, while this one waits for its answer
            with(&p, 2, |o| {
                let mut g = o.open_of("pd", "group").unwrap().clone();
                g.members.push("disk/h2".into());
                o.set_open("pd", "group", g);
                o.set_open("pd", "new", open("disk/h3"));
            });
            let mut g = s.open_of("pd", "group").unwrap().clone();
            g.remote_state = Some("acknowledged".into());
            s.set_open("pd", "group", g);
            s.close("pd", "over");
        });
        let st = State::load(&p).unwrap();
        let g = st.open_of("pd", "group").unwrap();
        assert_eq!((g.members.clone(), g.remote_state.as_deref()), (vec!["disk/h1".to_string(), "disk/h2".into()], Some("acknowledged")));
        assert!(st.open_of("pd", "new").is_some() && st.open_of("pd", "over").is_none());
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
