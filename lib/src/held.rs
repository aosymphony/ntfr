//! THE ALERTS THE ON-CALL TOOLS HOLD OPEN (PagerDuty, Opsgenie, Splunk
//! On-Call, Alertmanager): kept in the state with their MEMBERS — the problems
//! `<trigger>/<asset>` that came under one dedup key (a correlated group) — for
//! `aoex ntfr sync acknowledgements`, and ended at the far end only when the
//! last member is over: one member's recovery does not close the incident of
//! the others.

use crate::{Action, Channel, Event, State};

/// The name the state keeps the channel's alerts under; none for a channel
/// that holds nothing open.
fn kept_as(c: &Channel, name: &str) -> Option<String> {
    match c {
        Channel::Pagerduty(_) | Channel::Opsgenie(_) | Channel::SplunkOncall(_) => Some(name.to_string()),
        Channel::Alertmanager(a) => Some(format!("alertmanager:{}", a.url)),
        _ => None,
    }
}

/// Deliver `ev` by `send` and keep the book of what the channel holds open.
pub fn deliver(c: &Channel, name: &str, ev: &Event, st: &mut State, send: impl FnOnce(&mut State) -> Result<String, String>) -> Result<String, String> {
    let Some(kept) = kept_as(c, name) else { return send(st) };
    let key = ev.dedup_key();
    // a member is a problem; another family's event under one key (a job's next
    // run) is the same matter, whatever its subject
    let who = (ev.fields.contains_key("trigger") && ev.fields.contains_key("asset")).then(|| ev.subject());
    let before = st.open_of(&kept, &key).cloned();
    if ev.action == Action::Resolve {
        if let (Some(mut o), Some(who)) = (before.clone(), &who) {
            o.members.retain(|m| m != who);
            if !o.members.is_empty() {
                let left = o.members.join(", ");
                st.set_open(&kept, &key, o);
                return Ok(format!("not sent: {who} is over, still open under {key}: {left}"));
            }
        }
    }
    let said = send(st)?;
    match ev.action {
        Action::Resolve => {
            st.close(&kept, &key);
        }
        Action::Trigger => {
            let mut o = before.or_else(|| st.open_of(&kept, &key).cloned()).unwrap_or_else(|| crate::state::Open { at: chrono::Utc::now().timestamp(), ..Default::default() });
            if let Some(w) = who.filter(|w| !o.members.contains(w)) {
                // a member nobody has seen there yet: what came back was about the others
                o.members.push(w);
                o.synced = None;
            }
            o.severity = ev.severity;
            st.set_open(&kept, &key, o);
        }
    }
    Ok(said)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Config, Severity};

    // tests: send
    #[test]
    fn a_groups_incident_ends_with_its_last_member_only() {
        let c = Config::parse("[channel.pd]\nkind = \"pagerduty\"\nrouting_key = \"env:X\"\n[channel.h]\nkind = \"webhook\"\nurl = \"http://127.0.0.1:1\"\n").unwrap();
        let ev = |asset: &str, kind: &str| Event::new("moni", kind, Severity::Error, "x").field("trigger", "disk").field("asset", asset).dedup("moni.group:g1");
        let mut st = State::default();
        let mut sent = 0;
        let mut go = |ch: &str, e: Event, st: &mut State| deliver(&c.channel[ch], ch, &e, st, |_| { sent += 1; Ok("sent".into()) }).unwrap();
        assert_eq!(go("pd", ev("h1", "problem.opened"), &mut st), "sent");
        st.open.get_mut("pd|moni.group:g1").unwrap().synced = Some("acknowledged".into());
        assert_eq!(go("pd", ev("h1", "problem.escalated"), &mut st), "sent");
        assert_eq!(st.open_of("pd", "moni.group:g1").unwrap().synced.as_deref(), Some("acknowledged"), "the same member changes nothing");
        go("pd", ev("h2", "problem.opened"), &mut st);
        let o = st.open_of("pd", "moni.group:g1").unwrap();
        assert_eq!((o.members.clone(), o.synced.clone()), (vec!["disk/h1".to_string(), "disk/h2".into()], None), "the new member is acknowledged too");
        let held = go("pd", ev("h1", "problem.resolved"), &mut st);
        assert!(held.starts_with("not sent: disk/h1 is over") && held.ends_with("disk/h2"), "{held}");
        assert_eq!(go("pd", ev("h2", "problem.resolved"), &mut st), "sent");
        assert!(st.open_of("pd", "moni.group:g1").is_none());
        // a channel that holds nothing open hears every event
        go("h", ev("h1", "problem.opened"), &mut st);
        assert_eq!(go("h", ev("h1", "problem.resolved"), &mut st), "sent");
        assert!(st.open.is_empty());
        assert_eq!(sent, 6);
    }
}
