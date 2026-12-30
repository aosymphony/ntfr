//! FAMILIES THAT CHANGED THEIR NAME — and the events that are still on their way under the old one.
//!
//! An event is `<family>.<kind>`; its dedup key starts with the family
//! (`ifsv.incident:INC-1`). A family's queue may still hold events it wrote
//! before it was renamed, and a route may still be written with the old
//! name: the family part of an event, of a route's pattern and of a dedup
//! key is read as the family's name of today ([`current`], [`current_prefix`]),
//! so an alert opened under the old name is resolved by the event that
//! carries the new one, and the other way round.
//!
//! This file names the old names on purpose; the fleet's rename sweep
//! leaves it alone.

/// Old name → the family's name today.
pub const RENAMED: &[(&str, &str)] = &[
    // the parts of the suite icts (user 2026-12-16); icas and ifas with their names of today
    ("icas", "asim"),
    ("icsv", "icsm"),
    ("ifas", "asfm"),
    ("ifsv", "icsf"),
    ("iclc", "iclm"),
    // the asset families and the estate inventory (user 2026-12-20)
    ("pasm", "aspm"),
    ("uasm", "asum"),
    ("icam", "asim"),
    ("icaf", "asfm"),
    ("sprm", "asrm"),
    ("invt", "estm"),
    // the document families (user 2026-12-29)
    ("dmsp", "docp"),
    ("docs", "docu"),
];

/// The family's name today: of a pair, the name this program is built with
/// ([`crate::FAMILIES_NAMED_HERE`] — the names its own events and standard
/// kinds are written with); any other name is itself.
pub fn current(family: &str) -> &str {
    let live = |n: &str| crate::FAMILIES_NAMED_HERE.contains(&n);
    match RENAMED.iter().find(|(old, new)| *old == family || *new == family) {
        Some((old, new)) if live(new) && !live(old) => new,
        Some((old, new)) if live(old) && !live(new) => old,
        // a family this program names no kinds for: its old name is its name of today
        Some((old, new)) if *old == family && !live(old) => new,
        _ => family,
    }
}

/// `<family>.<rest>` (or the bare family) with the family's name of today.
pub fn current_prefix(name: &str) -> std::borrow::Cow<'_, str> {
    let (fam, rest) = match name.find('.') {
        Some(i) => (&name[..i], &name[i..]),
        None => (name, ""),
    };
    let now = current(fam);
    if now == fam {
        std::borrow::Cow::Borrowed(name)
    } else {
        std::borrow::Cow::Owned(format!("{now}{rest}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::routes::event_matches;
    use crate::{Event, Severity};

    #[test]
    fn an_old_name_reads_as_the_name_of_today_and_any_other_as_itself() {
        let desk = current("ifsv");
        assert!(desk == "ifsv" || desk == "icsf");
        assert_eq!((current("icsf"), current("moni")), (desk, "moni"), "both names of a pair are one family");
        assert_eq!(current_prefix("ifsv.incident:INC-1"), format!("{desk}.incident:INC-1"));
        assert_eq!(current_prefix("icsf.incident:INC-1"), format!("{desk}.incident:INC-1"));
        assert_eq!(current_prefix("ifsvx.incident"), "ifsvx.incident");
        assert_eq!(current_prefix("moni.problem:disk/h1"), "moni.problem:disk/h1");
        assert_eq!(current_prefix("ifsv"), desk);
        assert_eq!((current("invt"), current("estm"), current_prefix("invt.class:vm/a").as_ref()), ("estm", "estm", "estm.class:vm/a"), "a family without kinds of its own here");
        let assets = current("icas");
        assert_eq!((current("icam"), current("asim")), (assets, assets), "every old name of a family is the family");
        assert_eq!(crate::FAMILIES_NAMED_HERE.iter().filter(|f| **f == desk).count(), 1, "the name of today is the one this program is built with");
        for (old, new) in RENAMED {
            assert!(old != new && !RENAMED.iter().any(|(o, _)| o == new));
        }
    }

    /// An event the family queued before its rename, and one after: the same
    /// routes select both, whichever name the route was written with, and
    /// both share one dedup key — the resolution finds the open alert.
    #[test]
    fn an_event_and_a_route_under_the_old_name_meet_those_under_the_new_one() {
        for source in ["ifsv", "icsf"] {
            for pattern in ["ifsv.incident.*", "icsf.incident.*", "ifsv.incident.opened", "icsf.*", "desk.opened", "incident.opened"] {
                assert!(event_matches(pattern, source, "incident.opened"), "{pattern} / {source}");
            }
            assert!(event_matches("sla.breach", source, "incident.breached"), "{source}");
            assert!(!event_matches("moni.*", source, "incident.opened") && !event_matches("icsm.*", source, "incident.opened"));
        }
        let old = Event::new("ifsv", "incident.opened", Severity::Info, "INC-1 printer").field("incident", "INC-1");
        let new = Event::new("icsf", "incident.resolved", Severity::Info, "INC-1 printer").field("incident", "INC-1");
        assert_eq!(old.dedup_key(), new.dedup_key());
        let given = |d: &str| Event { dedup: Some(d.to_string()), ..old.clone() }.dedup_key();
        let key = format!("{}.incident:INC-1", current("ifsv"));
        assert_eq!((given("ifsv.incident:INC-1"), given("icsf.incident:INC-1"), given("my-own-key")), (key.clone(), key.clone(), "my-own-key".to_string()));
        assert_eq!(old.dedup_key(), key);
    }
}
