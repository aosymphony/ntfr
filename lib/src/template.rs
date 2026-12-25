//! MESSAGE TEMPLATES: the operator's wording of a notification, per channel
//! kind and per route (MiniJinja).
//!
//! ```toml
//! [template.short]                  # a named template
//! title = "{{ severity | upper }} {{ title }} on {{ host }}"
//! text  = "{{ text }}{% for k, v in fields | items %}\n{{ k }}: {{ v }}{% endfor %}"
//! kinds = ["twilio", "sns"]         # the default of these channel kinds
//! lang  = "de"                      # en (default) | de: the words of `severity_word`, `action_word`
//!
//! [[route]]
//! events = ["run.failed"]
//! channels = ["ops-chat"]
//! template = "short"                # every message of this route
//! ```
//!
//! A template replaces the event's TITLE (the mail's subject after its
//! `[SEVERITY]` mark, the chat message's head) and its TEXT (the body above
//! the fields); the layout of a destination (Block Kit, an Adaptive Card, a
//! PagerDuty summary) stays the destination's. Which template a delivery
//! uses: the route's `template`, else the template whose `kinds` names the
//! channel's kind, else none (the event as the family wrote it). A part a
//! template leaves out (`title` or `text`) stays as it was.
//!
//! The values a template reads: `event` (`wfen.run.failed`), `source`,
//! `kind`, `severity`, `severity_word` (in the template's language),
//! `action`, `action_word`, `title`, `text`, `fields` (a map), `labels`,
//! `link`, `host`, `at`, `dedup_key`, `channel`, `channel_kind`. A template
//! that cannot be compiled is refused when the configuration is read; one
//! that fails on an event leaves that event as it was and says why in the
//! delivery's detail. `aoex ntfr send --dry-run true` shows what each
//! channel would get.

use std::collections::BTreeMap;

use minijinja::Environment;
use serde::Deserialize;

use crate::{Action, Config, Event};

/// One template of the central file.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Template {
    /// the title (one line)
    #[serde(default)]
    pub title: Option<String>,
    /// the text (the body above the fields)
    #[serde(default)]
    pub text: Option<String>,
    /// the channel kinds it is the default of
    #[serde(default)]
    pub kinds: Vec<String>,
    /// `en` (default) | `de`
    #[serde(default)]
    pub lang: Option<String>,
}

/// The languages a template may name.
pub const LANGS: &[&str] = &["en", "de"];

/// The steps a template may take on one event (a runaway loop stops).
const FUEL: u64 = 50_000;

fn severity_word(ev: &Event, lang: &str) -> &'static str {
    match (lang, ev.severity) {
        ("de", crate::Severity::Info) => "Info",
        ("de", crate::Severity::Warning) => "Warnung",
        ("de", crate::Severity::Error) => "Fehler",
        ("de", crate::Severity::Critical) => "Kritisch",
        (_, s) => s.word(),
    }
}

fn action_word(ev: &Event, lang: &str) -> &'static str {
    match (lang, ev.action) {
        ("de", Action::Trigger) => "ausgelöst",
        ("de", Action::Resolve) => "behoben",
        (_, a) => a.word(),
    }
}

impl Template {
    fn lang(&self) -> &str {
        self.lang.as_deref().unwrap_or("en")
    }

    /// What is wrong with it.
    pub fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        if !LANGS.contains(&self.lang()) {
            out.push(format!("lang `{}`: {}", self.lang(), LANGS.join(" | ")));
        }
        if self.title.is_none() && self.text.is_none() {
            out.push("names neither `title` nor `text`".into());
        }
        for k in &self.kinds {
            if !crate::routes::CHANNEL_KINDS.contains(&k.as_str()) {
                out.push(format!("kind `{k}`: {}", crate::routes::CHANNEL_KINDS.join(" | ")));
            }
        }
        for (part, src) in [("title", &self.title), ("text", &self.text)] {
            if let Some(s) = src {
                if let Err(e) = env().template_from_str(s) {
                    out.push(format!("{part}: {e}"));
                }
            }
        }
        out
    }

    /// The event as this template words it for `channel` (of `kind`).
    pub fn render(&self, ev: &Event, channel: &str, kind: &str) -> Result<Event, String> {
        let env = env();
        let ctx = context(ev, channel, kind, self.lang());
        let one = |s: &str| env.render_str(s, &ctx).map_err(|e| e.to_string());
        let mut out = ev.clone();
        if let Some(t) = &self.title {
            out.title = one(t)?.lines().next().unwrap_or_default().trim().to_string();
        }
        if let Some(t) = &self.text {
            out.text = one(t)?;
        }
        Ok(out)
    }
}

fn env() -> Environment<'static> {
    let mut e = Environment::new();
    e.set_fuel(Some(FUEL));
    // plain text, never HTML: a destination escapes what it must
    e.set_auto_escape_callback(|_| minijinja::AutoEscape::None);
    e
}

fn context(ev: &Event, channel: &str, kind: &str, lang: &str) -> BTreeMap<&'static str, minijinja::Value> {
    use minijinja::Value as V;
    let mut m = BTreeMap::new();
    m.insert("event", V::from(ev.name()));
    m.insert("source", V::from(ev.source.clone()));
    m.insert("kind", V::from(ev.kind.clone()));
    m.insert("severity", V::from(ev.severity.word()));
    m.insert("severity_word", V::from(severity_word(ev, lang)));
    m.insert("action", V::from(ev.action.word()));
    m.insert("action_word", V::from(action_word(ev, lang)));
    m.insert("title", V::from(ev.title.clone()));
    m.insert("text", V::from(ev.text.clone()));
    m.insert("fields", V::from_serialize(&ev.fields));
    m.insert("labels", V::from_serialize(ev.label_pairs().into_iter().collect::<BTreeMap<_, _>>()));
    m.insert("link", V::from(ev.link.clone().unwrap_or_default()));
    m.insert("host", V::from(ev.host.clone()));
    m.insert("at", V::from(ev.at.clone()));
    m.insert("dedup_key", V::from(ev.dedup_key()));
    m.insert("channel", V::from(channel));
    m.insert("channel_kind", V::from(kind));
    m
}

/// The template a delivery to `channel` uses: the route's, else the default
/// of the channel's kind; `None` = the event as it is.
pub fn chosen<'c>(cfg: &'c Config, channel: &str, route_template: Option<&str>) -> Option<(&'c str, &'c Template)> {
    if let Some(n) = route_template {
        return cfg.template.get_key_value(n).map(|(k, t)| (k.as_str(), t));
    }
    let kind = cfg.channel.get(channel)?.kind();
    cfg.template.iter().find(|(_, t)| t.kinds.iter().any(|k| k == kind)).map(|(k, t)| (k.as_str(), t))
}

/// The event as `channel` gets it; a template that fails leaves it as it
/// was, with the reason.
pub fn apply(cfg: &Config, ev: &Event, channel: &str, route_template: Option<&str>) -> (Event, Option<String>) {
    let Some((name, t)) = chosen(cfg, channel, route_template) else { return (ev.clone(), None) };
    let kind = cfg.channel.get(channel).map(|c| c.kind()).unwrap_or("?");
    match t.render(ev, channel, kind) {
        Ok(e) => (e, None),
        Err(e) => (ev.clone(), Some(format!("template {name}: {e} (sent as written)"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Severity;

    fn cfg(extra: &str) -> Config {
        Config::parse(&format!(
            "[channel.chat]\nkind = \"webhook\"\nurl = \"http://127.0.0.1:1\"\n[channel.sms]\nkind = \"ntfy\"\nurl = \"http://127.0.0.1:1\"\ntopic = \"ops\"\n[template.short]\ntitle = \"{{{{ severity_word }}}}: {{{{ title }}}} ({{{{ fields.run }}}})\"\nkinds = [\"ntfy\"]\nlang = \"de\"\n[template.long]\ntext = \"Ereignis {{{{ event }}}} auf {{{{ host }}}}{{% for k, v in fields | items %}} {{{{ k }}}}={{{{ v }}}}{{% endfor %}}\"\n{extra}"
        ))
        .unwrap()
    }

    // tests: send
    #[test]
    fn a_template_words_the_title_and_text_per_kind_and_route_in_its_language() {
        let c = cfg("");
        let ev = Event::new("wfen", "run.failed", Severity::Error, "nightly failed").text("as written").field("run", "r7");
        // the kind's default: ntfy
        let (sms, why) = apply(&c, &ev, "sms", None);
        assert_eq!((sms.title.as_str(), sms.text.as_str(), why), ("Fehler: nightly failed (r7)", "as written", None));
        // no template for a webhook: as written
        assert_eq!(apply(&c, &ev, "chat", None).0.title, "nightly failed");
        // the route's wins over the kind's
        let (r, _) = apply(&c, &ev, "sms", Some("long"));
        assert_eq!((r.title.as_str(), r.text.starts_with("Ereignis wfen.run.failed auf ")), ("nightly failed", true));
        assert!(r.text.ends_with(" run=r7"), "{}", r.text);
    }

    // tests: channels
    #[test]
    fn a_broken_template_is_refused_and_a_failing_one_sends_as_written() {
        let e = Config::parse("[template.bad]\ntitle = \"{{ title \"\n").unwrap_err();
        assert!(e.contains("template bad: title"), "{e}");
        let e = Config::parse("[template.x]\ntitle = \"t\"\nlang = \"fr\"\nkinds = [\"fax\"]\n").unwrap_err();
        assert!(e.contains("lang `fr`") && e.contains("kind `fax`"), "{e}");
        let e = Config::parse("[channel.a]\nkind = \"webhook\"\nurl = \"http://127.0.0.1:1\"\n[[route]]\nevents = [\"x.y\"]\nchannels = [\"a\"]\ntemplate = \"nope\"\n").unwrap_err();
        assert!(e.contains("no template `nope`"), "{e}");
        let c = cfg("[template.loop]\ntitle = \"{% for i in range(100000) %}{% for j in range(100000) %}x{% endfor %}{% endfor %}\"\n");
        let ev = Event::new("wfen", "run.failed", Severity::Error, "t");
        let (out, why) = apply(&c, &ev, "chat", Some("loop"));
        assert_eq!(out.title, "t");
        assert!(why.unwrap().contains("template loop"));
    }
}
