//! `kind = "broker"` — A NOTICE STARTS A CARD: the notice goes onto a bus of
//! the workflow engine (`aoex wfen send broker`), and a trigger that reads
//! the bus starts the card it names. So every family's notice can start one,
//! and none of them starts anything itself.
//!
//! The event on the bus: type `ao.notice.<family>.<kind>`, the notice's
//! subject, and the notice as its payload. Its id is the message's id, else
//! the dedup key with the moment: a notice sent again starts nothing twice.

use std::time::Duration;

use fndn_prim::call::{Call, Outcome};
use serde::Deserialize;

use crate::Event;

/// The bus where none is named: the estate's own.
pub const ESTATE: &str = "estate";

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Broker {
    /// the bus (`aoex wfen list brokers`); default `estate`
    #[serde(default)]
    pub bus: Option<String>,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
}

impl Broker {
    pub fn bus(&self) -> &str {
        self.bus.as_deref().map(str::trim).unwrap_or(ESTATE)
    }
    pub fn problems(&self) -> Vec<String> {
        let b = self.bus();
        let word = b.starts_with(|c: char| c.is_ascii_lowercase()) && b.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
        if word { Vec::new() } else { vec![format!("bus `{b}`: small letters, digits and `-`")] }
    }
}

/// The words of `aoex wfen send broker` for one notice.
fn words(b: &Broker, ev: &Event) -> Vec<String> {
    let id = ev.id.clone().filter(|i| !i.is_empty()).unwrap_or_else(|| format!("{}@{}:{}", ev.dedup_key(), ev.at, ev.action.word()));
    let kind = format!("ao.notice.{}", ev.name());
    let source = format!("//{}/ntfr", ev.host);
    let payload = ev.to_json().to_string();
    let mut w: Vec<String> = vec!["send".into(), "broker".into()];
    for (flag, v) in [("--bus", b.bus()), ("--type", kind.as_str()), ("--source", source.as_str()), ("--subject", ev.subject().as_str()), ("--id", id.as_str()), ("--payload", payload.as_str())] {
        if !v.is_empty() {
            w.extend([flag.to_string(), v.to_string()]);
        }
    }
    w
}

pub fn send(b: &Broker, ev: &Event) -> Result<String, String> {
    send_by(Call::family_named("wfen"), b, ev)
}

fn send_by(call: Call, b: &Broker, ev: &Event) -> Result<String, String> {
    let limit = Duration::from_secs(b.timeout_secs.unwrap_or(30));
    match call.args(words(b, ev)).timeout(limit).run() {
        Outcome::Exited(e) if e.success() => Ok(format!("on the bus {}", b.bus())),
        Outcome::Exited(e) => Err(e.stderr_text().lines().rev().find(|l| !l.trim().is_empty()).map(|l| l.trim().to_string()).unwrap_or_else(|| format!("wfen: {}", e.status))),
        Outcome::TimedOut { after, .. } => Err(format!("wfen: no answer within {} s", after.as_secs())),
        Outcome::Absent(e) | Outcome::Failed(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Config, Severity};

    fn notice() -> Event {
        Event::new("iclm", "patch.failed", Severity::Error, "web-01 not patched").label("host", "web-01").text("a 'quoted' body")
    }

    #[test]
    fn a_notice_is_one_event_of_the_bus_and_the_same_one_when_sent_again() {
        let c = Config::parse("[channel.cards]\nkind = \"broker\"\nbus = \"notices\"\n").unwrap();
        let crate::Channel::Broker(b) = &c.channel["cards"] else { panic!("no broker") };
        assert_eq!((c.channel["cards"].kind(), c.channel["cards"].target().as_str()), ("broker", "bus notices of the workflow engine"));
        let ev = notice();
        let w = words(b, &ev);
        let of = |f: &str| w.iter().position(|x| x == f).map(|i| w[i + 1].as_str());
        assert_eq!((of("--bus"), of("--type")), (Some("notices"), Some("ao.notice.iclm.patch.failed")));
        let sent: serde_json::Value = serde_json::from_str(of("--payload").unwrap()).unwrap();
        assert_eq!((sent["fields"]["host"].as_str(), sent["text"].as_str()), (Some("web-01"), Some("a 'quoted' body")));
        assert_eq!(words(b, &ev), w, "the same notice, the same id");
        let mut later = ev.clone();
        later.at = "2027-01-01T00:00:00Z".into();
        assert_ne!(words(b, &later), w, "the next failure is another event");
        later.id = Some("m-1".into());
        assert!(words(b, &later).windows(2).any(|x| x == ["--id", "m-1"]));
    }

    #[test]
    fn a_bus_that_refuses_is_a_failed_delivery_and_a_wrong_name_is_refused_when_read() {
        let b = Broker { bus: None, timeout_secs: None };
        assert_eq!(b.bus(), "estate");
        assert_eq!(send_by(Call::program("true"), &b, &notice()).unwrap(), "on the bus estate");
        assert!(send_by(Call::program("false"), &b, &notice()).is_err());
        assert!(send_by(Call::program("/no/such/program"), &b, &notice()).is_err());
        for bad in ["", "../x", "Notices", "-b"] {
            let e = Config::parse(&format!("[channel.c]\nkind = \"broker\"\nbus = \"{bad}\"\n")).unwrap_err();
            assert!(e.contains("small letters"), "{bad}: {e}");
        }
    }
}
