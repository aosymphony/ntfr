//! THE SOCKET OF THE SERVICE DESKS: the notifier keeps the channel, the
//! routes and the state; a destination that opens a ticket in a service desk
//! ([`KINDS`]) comes with the add-on ntfr.enterprise, whose binary registers
//! it here ([`register`]) before a configuration is read. Without it such a
//! channel is read, shown and refused when something is sent to it — the
//! other channels of the file are not touched.

use std::fmt::Debug;
use std::sync::{Arc, OnceLock};

use serde_json::Value;

use crate::{Event, State};

/// The channel kinds that open a ticket in a service desk.
pub const KINDS: &[&str] = &["icsf", "servicenow", "jira-sm", "jira", "bmc"];

/// One configured service desk.
pub trait Destination: Debug + Send + Sync {
    /// what is missing or wrong, each with the key to set
    fn problems(&self) -> Vec<String>;
    /// where it delivers, without a secret
    fn target(&self) -> String;
    /// Deliver: one ticket per dedup key, kept in the state under the channel's name.
    fn send(&self, channel: &str, ev: &Event, st: &mut State) -> Result<String, String>;
    /// What a first delivery would send (`method`, `url`, `body`), for the dry run.
    fn preview(&self, ev: &Event) -> Value;
    /// Read the open tickets of the channel back ([`SyncRow`] each).
    fn sync(&self, channel: &str, st: &mut State, dry_run: bool, ack: Acknowledger<'_>) -> Vec<SyncRow>;
}

/// Acknowledges a problem in AO: trigger, asset, comment, by whom.
pub type Acknowledger<'a> = &'a dyn Fn(&str, &str, &str, &str) -> Result<String, String>;

/// One line of `sync tickets`.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct SyncRow {
    pub channel: String,
    pub key: String,
    pub number: Option<String>,
    pub state: Option<String>,
    /// none · acknowledge · would acknowledge · error
    pub action: String,
    pub detail: String,
}

/// A kind of service desk: its word and how its channel is read.
pub struct Kind {
    pub kind: &'static str,
    pub read: fn(toml::Table) -> Result<Arc<dyn Destination>, String>,
}

static REGISTERED: OnceLock<&'static [Kind]> = OnceLock::new();

/// Register the kinds an add-on brings (once, before a configuration is read).
pub fn register(kinds: &'static [Kind]) {
    let _ = REGISTERED.set(kinds);
}

/// Are the service desks there?
pub fn registered() -> bool {
    REGISTERED.get().is_some_and(|k| !k.is_empty())
}

/// What the open edition says of a service desk.
pub fn not_in_edition(what: &str) -> String {
    format!("E501 not_in_edition: {what} comes with the add-on ntfr.enterprise (edition Standard), which is not installed here")
}

/// A channel of one of [`KINDS`].
#[derive(Debug, Clone)]
pub struct Desk {
    pub kind: &'static str,
    /// none without the add-on
    pub to: Option<Arc<dyn Destination>>,
}

impl Desk {
    /// `Ok(None)`: the kind is no service desk.
    pub(crate) fn read(mut t: toml::Table) -> Result<Option<Self>, String> {
        let Some(kind) = t.get("kind").and_then(|k| k.as_str()).and_then(|k| KINDS.iter().find(|d| **d == k)) else { return Ok(None) };
        t.remove("kind");
        let k = REGISTERED.get().and_then(|r| r.iter().find(|r| r.kind == *kind));
        Ok(Some(Desk { kind, to: k.map(|k| (k.read)(t)).transpose()? }))
    }

    /// The destination, or why there is none.
    pub fn there(&self) -> Result<&dyn Destination, String> {
        self.to.as_deref().ok_or_else(|| not_in_edition(&format!("a channel of kind {}", self.kind)))
    }
}

/// `aoex-moni acknowledge problem --trigger T --asset A --comment C --by B`
/// (`AO_MONI_BIN` names another binary): how a ticket someone works on
/// acknowledges its problem.
pub fn moni_acknowledge(trigger: &str, asset: &str, comment: &str, by: &str) -> Result<String, String> {
    let bin = std::env::var("AO_MONI_BIN").ok().filter(|b| !b.trim().is_empty()).unwrap_or_else(|| "aoex-moni".into());
    // at most a minute: a moni that hangs holds up no run of `sync tickets`
    let out = match fndn_prim::call::Call::program(&bin).args(["acknowledge", "problem", "--trigger", trigger, "--asset", asset, "--comment", comment, "--by", by]).timeout(std::time::Duration::from_secs(60)).run() {
        fndn_prim::call::Outcome::Exited(e) => e,
        fndn_prim::call::Outcome::TimedOut { after, .. } => return Err(format!("{bin}: no answer within {} s", after.as_secs())),
        fndn_prim::call::Outcome::Absent(e) | fndn_prim::call::Outcome::Failed(e) => return Err(e),
    };
    let said = format!("{}{}", out.stdout_text(), out.stderr_text()).trim().to_string();
    if out.status.success() {
        Ok(said)
    } else if said.contains("already acknowledged") {
        Ok("already acknowledged".into())
    } else {
        Err(if said.is_empty() { format!("{bin}: exit {}", out.status) } else { said })
    }
}

#[cfg(test)]
mod tests {
    use crate::{Config, Event, Severity, State};

    #[test]
    fn without_the_add_on_a_service_desk_is_shown_and_refuses_the_others_stay() {
        let c = Config::parse("[channel.sn]\nkind = \"servicenow\"\ninstance = \"acme\"\n[channel.h]\nkind = \"webhook\"\nurl = \"http://127.0.0.1:9/x\"\n").unwrap();
        assert_eq!(c.channel["sn"].kind(), "servicenow");
        assert!(c.problems().is_empty() && c.notes()[0].contains("ntfr.enterprise"), "{:?}", c.notes());
        let e = crate::send_with(&c.channel["sn"], "sn", &Event::new("moni", "problem.opened", Severity::Error, "x"), &mut State::default()).unwrap_err();
        assert!(e.contains("E501") && e.contains("edition Standard"), "{e}");
        assert!(Config::parse("[channel.x]\nkind = \"nope\"\n").unwrap_err().contains("channel x"));
    }
}
