//! TOLD LATER: an event a silence, a maintenance window, an inhibiting alert
//! or the route's own hours held back is told when that is over, if what it
//! speaks of is still open.
//!
//! ```toml
//! [[route]]
//! name = "db"
//! events = ["moni.problem.*"]
//! channels = ["ops-chat"]
//! later = true
//! ```
//!
//! - Only a route that says `later = true`: an event that has no end (a
//!   report, a failed run) would come late and be of no use.
//! - The resolution or the acknowledgement of the cause forgets it.
//! - `aoex ntfr deliver digests` (scheduled every minute) tells what is due,
//!   once: the message goes under an id, so a second program or a run that
//!   was stopped sends only what is still missing.

use crate::routes::Effective;
use crate::state::State;
use crate::{Config, Event};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;

/// How long an event waits at most: a cause of which nothing was heard for
/// longer is no news any more.
const WAIT_SECS: i64 = 86_400 * 35;

/// An event a route held back.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Later {
    pub route: String,
    pub dedup_key: String,
    pub event: Value,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub labels: Vec<String>,
    /// unix seconds of the first time it was held back
    pub since: i64,
    /// what held it back last
    pub why: String,
}

impl State {
    /// `route` holds `ev` back for `why`.
    pub(crate) fn keep_for_later(&mut self, route: &str, ev: &Event, why: &str, now: i64) {
        let dedup_key = ev.dedup_key();
        let k = format!("{route}|{dedup_key}");
        let since = self.later.get(&k).map_or(now, |l| l.since);
        let l = Later { route: route.into(), dedup_key, event: ev.to_json(), labels: ev.labels.clone(), since, why: why.into() };
        if self.later.get(&k) != Some(&l) {
            self.later.insert(k, l);
            self.dirty = true;
        }
    }

    /// The cause has ended, or somebody works on it: nothing of it is told later.
    pub(crate) fn forget_later(&mut self, dedup_key: &str) {
        let before = self.later.len();
        self.later.retain(|_, l| l.dedup_key != dedup_key);
        self.dirty |= before != self.later.len();
    }

    pub(crate) fn prune_later(&mut self, now: i64) {
        let before = self.later.len();
        self.later.retain(|_, l| now - l.since < WAIT_SECS);
        self.dirty |= before != self.later.len();
    }
}

/// Tell what is held back no longer. `load` gives the routes an event of a
/// family (and its product) meets.
pub fn tell<'c>(cfg: &'c Config, state: &Path, now: DateTime<Utc>, dry_run: bool, load: &dyn Fn(&Event) -> Result<Effective<'c>, String>) -> Vec<crate::digest::Sent> {
    let mut out = Vec::new();
    let seen = State::read(state);
    for (k, l) in &seen.later {
        let row = |ok: bool, channels: Vec<String>, detail: String| crate::digest::Sent { key: k.clone(), route: l.route.clone(), events: 1, channels, ok, detail };
        let ev = match Event::from_json(&l.event, &l.labels) {
            Ok(mut ev) => {
                ev.id = Some(format!("later|{k}|{}", l.since));
                ev
            }
            Err(e) => {
                out.push(row(false, Vec::new(), format!("held back, and it does not read: {e}")));
                continue;
            }
        };
        if crate::silence::held_back(cfg, &seen, &ev, now).is_some() {
            continue;
        }
        let mut eff = match load(&ev) {
            Ok(e) => e,
            Err(e) => {
                out.push(row(false, Vec::new(), e));
                continue;
            }
        };
        eff.only = Some(l.route.clone());
        // as the route decides now, on a copy
        let ds = eff.decide(&ev, now, &mut seen.clone(), true);
        let going = ds.iter().any(|d| !d.channels.is_empty() || d.begins.is_some());
        if ds.iter().any(|d| d.held) {
            continue;
        }
        if dry_run {
            if going {
                out.push(row(true, ds.iter().flat_map(|d| d.channels.clone()).collect(), format!("due: {} ({} is over)", ev.title, l.why)));
            }
            continue;
        }
        let sent = eff.dispatch_at(&ev, now, true);
        let failed: Vec<String> = sent.deliveries.iter().filter(|d| !d.ok).map(|d| format!("{} FAILED {}", d.channel, d.detail)).collect();
        let done = sent.already || failed.is_empty() || {
            // a fallback stood in: nothing is missing
            State::read(state).messages.get(ev.id.as_deref().unwrap_or_default()).is_some_and(|m| m.left.is_empty())
        };
        if done {
            crate::state::with(state, now.timestamp(), |st| {
                // held back anew in the meantime: that one stays
                if st.later.get(k).is_some_and(|x| x.since == l.since) {
                    st.later.remove(k);
                    st.dirty = true;
                }
            });
        }
        if !sent.deliveries.is_empty() {
            let ok = sent.deliveries.iter().filter(|d| d.ok).map(|d| format!("{} ok", d.channel));
            out.push(row(done, sent.deliveries.iter().map(|d| d.channel.clone()).collect(), ok.chain(failed).collect::<Vec<_>>().join("; ")));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::routes::Layer;
    use crate::silence::Silence;
    use crate::Severity;

    fn at(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
    }

    // tests: deliver digests, add silence
    #[test]
    fn a_problem_still_open_when_its_silence_ends_is_told_once() {
        let d = tempfile::tempdir().unwrap();
        let state = d.path().join("state.json");
        let told = crate::testkit::Mock::ok();
        let mut cfg = Config::parse(&format!("[channel.f]\nkind = \"webhook\"\nurl = \"{}\"\n[[route]]\nname = \"db\"\nevents = [\"moni.problem.*\"]\nchannels = [\"f\"]\nlater = true\n[[route]]\nname = \"plain\"\nevents = [\"moni.problem.*\"]\nchannels = [\"f\"]\n", told.url("/f"))).unwrap();
        cfg.silences = vec![Silence { id: "sil-1".into(), events: vec!["moni.problem.*".into()], matchers: Vec::new(), from: "2026-12-23T10:00:00Z".into(), to: "2026-12-23T12:00:00Z".into(), by: "alice".into(), at: String::new(), comment: String::new() }];
        let cfg = &cfg;
        let load = |_: &Event| Ok(Effective::with_layers(cfg, vec![Layer { family: "ao".into(), role: "ao", path: None, routes: cfg.route.clone() }], state.clone()));
        let ev = |kind: &str, asset: &str| Event::new("moni", kind, Severity::Error, &format!("{asset} down")).field("asset", asset).field("trigger", "ping");
        let told = || told.requests().len();
        let during = at("2026-12-23T11:00:00Z");
        for asset in ["db1", "db2"] {
            load(&ev("problem.opened", asset)).unwrap().dispatch_at(&ev("problem.opened", asset), during, true);
        }
        assert_eq!(told(), 0, "silenced");
        assert!(tell(cfg, &state, during, false, &load).is_empty(), "the silence holds");
        // db2 ends in the silence: its resolution is told, its problem never
        let end = ev("problem.resolved", "db2");
        load(&end).unwrap().dispatch_at(&end, during, true);
        let before = told();
        let after = at("2026-12-23T12:01:00Z");
        let due = tell(cfg, &state, after, true, &load);
        assert_eq!((due.len(), told()), (1, before), "a dry run sends nothing: {due:?}");
        let sent = tell(cfg, &state, after, false, &load);
        assert_eq!((sent.len(), sent[0].ok, sent[0].route.contains("db")), (1, true, true), "{sent:?}");
        assert_eq!(told(), before + 1, "by the route that asks for it, not by the other");
        assert!(tell(cfg, &state, after, false, &load).is_empty(), "once");
        assert_eq!(told(), before + 1);
    }

    // tests: deliver digests
    #[test]
    fn an_event_out_of_the_routes_hours_waits_for_them() {
        let d = tempfile::tempdir().unwrap();
        let state = d.path().join("state.json");
        let told = crate::testkit::Mock::ok();
        let cfg = Config::parse(&format!("[calendar.office]\ntimezone = \"UTC\"\ndays = [\"mon-fri\"]\nhours = \"08:00-17:00\"\n[channel.f]\nkind = \"webhook\"\nurl = \"{}\"\n[[route]]\nname = \"db\"\nevents = [\"moni.problem.*\"]\nchannels = [\"f\"]\nwhen = \"in-hours\"\ncalendar = \"office\"\nlater = true\n", told.url("/f"))).unwrap();
        let cfg = &cfg;
        let load = |_: &Event| Ok(Effective::with_layers(cfg, vec![Layer { family: "ao".into(), role: "ao", path: None, routes: cfg.route.clone() }], state.clone()));
        let ev = Event::new("moni", "problem.opened", Severity::Error, "db1 down").field("asset", "db1").field("trigger", "ping");
        let night = at("2026-12-23T03:00:00Z");
        load(&ev).unwrap().dispatch_at(&ev, night, true);
        assert!(tell(cfg, &state, at("2026-12-23T07:59:00Z"), false, &load).is_empty() && told.requests().is_empty());
        assert_eq!(tell(cfg, &state, at("2026-12-23T08:00:00Z"), false, &load).len(), 1);
        assert_eq!(told.requests().len(), 1);
    }
}
