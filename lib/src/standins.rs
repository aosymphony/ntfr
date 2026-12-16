//! STAND-INS KEPT BY COMMAND: who takes a rota's duty for a while, put in and
//! taken out without editing the configuration (`aoex ntfr add override`,
//! `remove override`, `list overrides`).
//!
//! They lie beside the notifier's state (`$AO_DATA/state/ntfr/overrides.json`,
//! AO_NOTIFY_STATE's directory when that is set) and are read with the
//! configuration: a rota asks its stand-ins before its own turns, the newest
//! kept one first, then the file's `[[rota.<name>.override]]`. A stand-in
//! that ended is kept 30 days, to be shown.

use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::rota::Override;
use crate::Config;

/// One stand-in (the times are local to its rota, `YYYY-MM-DDTHH:MM`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Standin {
    pub id: String,
    pub rota: String,
    pub member: String,
    pub from: String,
    pub to: String,
    /// who put it in, and when (RFC 3339)
    pub by: String,
    pub at: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub comment: String,
}

const KEPT_DAYS: i64 = 30;

/// The file: beside the notifier's state.
pub fn path() -> PathBuf {
    crate::state::path().with_file_name("overrides.json")
}

/// Every stand-in kept, newest first; no file = none.
pub fn load(p: &Path) -> Result<Vec<Standin>, String> {
    match std::fs::read(p) {
        Ok(b) => serde_json::from_slice(&b).map_err(|e| format!("{}: {e}", p.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(format!("{}: {e}", p.display())),
    }
}

/// Change the file under its lock (two people at once lose nothing).
fn change<T>(p: &Path, f: impl FnOnce(&mut Vec<Standin>) -> Result<T, String>) -> Result<T, String> {
    let say = |e: std::io::Error| format!("{}: {e}", p.display());
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(say)?;
    }
    let lock = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(p.with_extension("json.lock")).map_err(say)?;
    lock.lock().map_err(say)?;
    let mut all = load(p)?;
    let out = f(&mut all)?;
    let tmp = p.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(&all).map_err(|e| e.to_string())?).map_err(say)?;
    std::fs::rename(&tmp, p).map_err(say)?;
    Ok(out)
}

/// Put a stand-in in: the rota and the person must be in the configuration,
/// the time must not be over. The same stand-in twice is refused.
pub fn add(cfg: &Config, p: &Path, mut s: Standin, now: DateTime<Utc>) -> Result<Standin, String> {
    let rota = cfg.rota.get(&s.rota).ok_or_else(|| format!("--rota {}: no rota `{0}`", s.rota))?;
    let mut one = rota.clone();
    one.overrides = vec![Override { member: s.member.clone(), from: s.from.clone(), to: s.to.clone() }];
    let wrong = one.problems(&cfg.person);
    if !wrong.is_empty() {
        return Err(wrong.join("; "));
    }
    let today = now.with_timezone(&rota.tz()?).naive_local().format("%Y-%m-%dT%H:%M").to_string();
    if s.to <= today {
        return Err(format!("--to {}: over already ({today} in {})", s.to, rota.timezone));
    }
    change(p, |all| {
        if let Some(x) = all.iter().find(|x| (&x.rota, &x.member, &x.from, &x.to) == (&s.rota, &s.member, &s.from, &s.to)) {
            return Err(format!("there already as {}", x.id));
        }
        let n = all.iter().filter_map(|x| x.id.strip_prefix("ovr-")?.parse::<u64>().ok()).max().unwrap_or(0) + 1;
        s.id = format!("ovr-{n}");
        let keep = (now - chrono::Duration::days(KEPT_DAYS)).format("%Y-%m-%dT%H:%M").to_string();
        // the newest number stays, so an id is never given twice
        all.retain(|x| x.to >= keep);
        all.insert(0, s.clone());
        Ok(s)
    })
}

/// Take a stand-in out; the one taken out.
pub fn remove(p: &Path, id: &str) -> Result<Standin, String> {
    change(p, |all| {
        let i = all.iter().position(|x| x.id == id).ok_or_else(|| format!("--id {id}: no such override (`aoex ntfr list overrides`; one written in the configuration is removed there)"))?;
        Ok(all.remove(i))
    })
}

/// The kept stand-ins put before the file's, for the rotas it has. A file
/// that cannot be read is said and holds no notification back.
pub fn apply(cfg: &mut Config) {
    if cfg.rota.is_empty() {
        return;
    }
    match load(&path()) {
        Ok(all) => merge(cfg, &all),
        Err(e) => eprintln!("the on-call overrides are not in force: {e}"),
    }
}

fn merge(cfg: &mut Config, all: &[Standin]) {
    for s in all.iter().rev().filter(|s| cfg.person.contains_key(&s.member)) {
        if let Some(r) = cfg.rota.get_mut(&s.rota) {
            r.overrides.insert(0, Override { member: s.member.clone(), from: s.from.clone(), to: s.to.clone() });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> Config {
        Config::parse("[channel.a]\nkind = \"webhook\"\nurl = \"http://127.0.0.1:1\"\n[person.alice]\nchannels = [\"a\"]\n[person.bob]\nchannels = [\"a\"]\n[person.carol]\nchannels = [\"a\"]\n[rota.ops]\ntimezone = \"Europe/Berlin\"\nmembers = [\"alice\"]\nstart = \"2026-12-07\"\n[[rota.ops.override]]\nmember = \"bob\"\nfrom = \"2026-12-24T00:00\"\nto = \"2026-12-27T00:00\"\n").unwrap()
    }
    fn s(member: &str, from: &str, to: &str) -> Standin {
        Standin { id: String::new(), rota: "ops".into(), member: member.into(), from: from.into(), to: to.into(), by: "alice".into(), at: "2026-12-16T10:00:00Z".into(), comment: String::new() }
    }

    // tests: add override, remove override, list overrides
    #[test]
    fn a_stand_in_takes_the_duty_for_its_time_the_newest_first_and_gives_it_back() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("overrides.json");
        let at = |t: &str| DateTime::parse_from_rfc3339(t).unwrap().with_timezone(&Utc);
        let now = at("2026-12-16T10:00:00Z");
        let c = cfg();
        for (bad, why) in [
            (s("dave", "2026-12-20T00:00", "2026-12-21T00:00"), "no person"),
            (s("bob", "2026-12-21T00:00", "2026-12-20T00:00"), "not before"),
            (s("bob", "tomorrow", "2026-12-20T00:00"), "a local time"),
            (s("bob", "2026-12-01T00:00", "2026-12-16T11:00"), "over already"),
            (Standin { rota: "net".into(), ..s("bob", "2026-12-20T00:00", "2026-12-21T00:00") }, "no rota"),
        ] {
            let e = add(&c, &p, bad, now).unwrap_err();
            assert!(e.contains(why), "{e}");
        }
        assert!(load(&p).unwrap().is_empty(), "a refused one is not kept");
        let one = add(&c, &p, s("carol", "2026-12-25T00:00", "2026-12-26T00:00"), now).unwrap();
        assert_eq!(one.id, "ovr-1");
        assert!(add(&c, &p, s("carol", "2026-12-25T00:00", "2026-12-26T00:00"), now).unwrap_err().contains("ovr-1"));
        let two = add(&c, &p, s("alice", "2026-12-25T12:00", "2026-12-25T18:00"), now).unwrap();
        let on = |t: &str| {
            let mut c = cfg();
            merge(&mut c, &load(&p).unwrap());
            c.rota["ops"].on_duty(at(t)).unwrap().0
        };
        assert_eq!((on("2026-12-24T10:00:00Z"), on("2026-12-25T10:00:00Z"), on("2026-12-25T12:00:00Z"), on("2026-12-28T10:00:00Z")), ("bob".into(), "carol".into(), "alice".into(), "alice".into()), "the file's, the kept one before the file's, the newest before both, the turn");
        assert_eq!(remove(&p, &one.id).unwrap().member, "carol");
        assert!(remove(&p, &one.id).is_err());
        assert_eq!((on("2026-12-25T10:00:00Z"), load(&p).unwrap().len(), two.id), ("bob".into(), 1, "ovr-2".into()));
    }
}
