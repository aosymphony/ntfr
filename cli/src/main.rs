//! `aoex ntfr` — THE SHARED NOTIFIER (family ntfr).
//!
//! User decision C1 (2026-10-30: one notifier every family hands its
//! notifications to; routes per family, user-approved 2026-10-31), its own
//! family since the rename round, phase R3 (2026-10-31: "yes, take ntfr"):
//!
//! - `aoex ntfr channels` — the channels, calendars and default routes of
//!   `$AO_HOME/config/ntfr/notify.toml`, without their secrets, and what is
//!   wrong with the file;
//! - `aoex ntfr routes [--family F]` — the routes in force for a family,
//!   where each comes from and how it stands;
//! - `aoex ntfr events` — the standard events routes name;
//! - `aoex ntfr test [--channel C]… | --family F --event E` — a test
//!   notification straight to the channels, or through a family's effective
//!   routes;
//! - `aoex ntfr send --event SOURCE.KIND --title T …` — a notification
//!   where the routes send it, or to the named channels;
//! - `aoex ntfr config migrate` — copy the central file (and the state) from
//!   family ao's old place to ntfr's, once, explicitly.
//!
//! `aoex ntfr …` forwards here for one release.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use ntfr_lib::routes::{Decision, EffectiveRoute, FamilyRoutes, Layer};
use ntfr_lib::{config_path, default_config_path, family_routes_path, legacy_config_path, Action, Config, Delivery, Effective, Event, Severity, STANDARD_EVENTS};
use clap::{Parser, Subcommand};
use serde_json::{json, Value};

/// The shared notifier every family hands its notifications to — mail,
/// webhook, chat (Slack, Teams, Mattermost, Matrix), on-call (PagerDuty,
/// Opsgenie/JSM, Alertmanager), SMS (Twilio, AWS SNS), push (ntfy, Gotify),
/// syslog/CEF and isvf incidents. Channels and the default routes live in
/// `$AO_HOME/config/ntfr/notify.toml` (AO_NOTIFY_CONFIG names another file;
/// the old `$AO_HOME/config/ao/notify.toml` is read while the new one does
/// not exist), a family's own routes in `$AO_HOME/config/<family>/notify.toml`.
#[derive(Parser)]
#[command(name = "aoex-ntfr", bin_name = "aoex ntfr", version, disable_help_subcommand = true)]
struct Cli {
    /// The notifier's central configuration file (default
    /// `$AO_HOME/config/ntfr/notify.toml`, else the old
    /// `$AO_HOME/config/ao/notify.toml` while only that one exists).
    #[arg(long, global = true, env = "AO_NOTIFY_CONFIG", value_name = "NOTIFY_CONFIG")]
    notify_config: Option<PathBuf>,
    #[command(subcommand)]
    command: Top,
}

#[derive(Subcommand)]
enum Top {
    #[command(flatten)]
    Notify(NotifyCmd),
    /// The notifier's configuration file: its place, and the one-time
    /// migration from family ao's old place.
    Config {
        #[command(subcommand)]
        cmd: ConfigCmd,
    },
    /// Create, change or delete one channel of the notifier's file.
    ///
    /// Writes `$AO_HOME/config/ntfr/notify.toml` (--notify-config another)
    /// in place, keeping its comments and the rest of it. A secret is given
    /// only by reference (`env:NAME`, `file:/path`): a file holding a plain
    /// secret, or a route naming a channel that is gone, is refused and
    /// nothing is written.
    Channel {
        #[command(subcommand)]
        cmd: ChannelCmd,
    },
    /// Create, change or delete one business-hours calendar of the
    /// notifier's file (what a route's `when` names).
    Calendar {
        #[command(subcommand)]
        cmd: CalendarCmd,
    },
    /// Write the man pages (`aoex-ntfr.1`, `aoex-ntfr-<verb>.1`).
    #[command(hide = true)]
    GenMan {
        #[arg(long, default_value = "cli/man")]
        out: PathBuf,
    },
    /// Dump the CLI surface spec (`specs/run/cli/cli.yaml`).
    #[command(hide = true, name = "gen-specs-cli")]
    GenSpecsCli {
        #[arg(long, default_value = "specs/run/cli/cli.yaml")]
        out: PathBuf,
    },
}

#[derive(Subcommand)]
enum ChannelCmd {
    /// Create a channel, or change fields of one.
    ///
    /// `--kind` names what it is (smtp, webhook, slack, …: `aoex ntfr
    /// channels` shows the form); a channel of another kind is replaced
    /// whole. Each `--set KEY=VALUE` sets one field: a number, true/false
    /// or a TOML array (`["a@x", "b@x"]`) as such, anything else as text.
    Set {
        /// The channel's name, as routes name it.
        #[arg(long, value_name = "NOTIFY_CHANNEL")]
        name: String,
        /// The channel's kind; empty = keep the existing channel's.
        #[arg(long, value_name = "NOTIFY_CHANNEL_KIND", default_value = "")]
        kind: String,
        /// One field, KEY=VALUE (repeatable).
        #[arg(long = "set", value_name = "NOTIFY_SET")]
        set: Vec<String>,
        /// JSON instead of text.
        #[arg(long)]
        json: bool,
    },
    /// Delete a channel. Refused while a route names it.
    Delete {
        /// The channel's name.
        #[arg(long, value_name = "NOTIFY_CHANNEL")]
        name: String,
        /// JSON instead of text.
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
enum CalendarCmd {
    /// Create a calendar, or change fields of one: `--set timezone=Europe/Berlin
    /// --set 'days=["mon-fri"]' --set hours=08:00-18:00 --set 'holidays=["2026-12-25"]'`.
    Set {
        /// The calendar's name, as a route's `when` names it.
        #[arg(long, value_name = "NOTIFY_CALENDAR")]
        name: String,
        /// One field, KEY=VALUE (repeatable).
        #[arg(long = "set", value_name = "NOTIFY_SET")]
        set: Vec<String>,
        /// JSON instead of text.
        #[arg(long)]
        json: bool,
    },
    /// Delete a calendar. Refused while a route names it.
    Delete {
        /// The calendar's name.
        #[arg(long, value_name = "NOTIFY_CALENDAR")]
        name: String,
        /// JSON instead of text.
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
enum ConfigCmd {
    /// Where the central file is read from now, the new and the old place,
    /// and whether a migration is due.
    Show {
        /// JSON instead of text.
        #[arg(long)]
        json: bool,
    },
    /// Move the notification configuration to its own family directory, once.
    ///
    /// Copy `$AO_HOME/config/ao/notify.toml` to
    /// `$AO_HOME/config/ntfr/notify.toml` (and the state file
    /// `$AO_DATA/state/ao/notify-state.json` to `state/ntfr/`), once. The old
    /// files are kept — remove them yourself when the new ones work.
    /// Refused when the new file exists and differs (--dry-run shows what
    /// would be done).
    Migrate {
        /// Say what would be copied, copy nothing.
        #[arg(long)]
        dry_run: bool,
        /// JSON instead of text.
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
enum NotifyCmd {
    /// Send a notification: where the effective routes of its family send
    /// its event, or to the named channels. Exit 1 when a delivery failed.
    Send {
        /// The event, `<source>.<kind>` (`wfen.run.failed`,
        /// `moni.problem.opened`); its source is the family whose routes
        /// apply.
        #[arg(long, value_name = "NOTIFY_EVENT")]
        event: String,
        /// One line: the mail's subject, the chat message's head.
        #[arg(long, value_name = "NOTIFY_TITLE")]
        title: String,
        /// The body.
        #[arg(long, value_name = "NOTIFY_TEXT", default_value = "")]
        text: String,
        /// info | warning | error | critical.
        #[arg(long, value_name = "NOTIFY_SEVERITY", default_value = "info")]
        severity: String,
        /// A named fact, KEY=VALUE (`run`, `command`, `card` are what route
        /// globs read; `family` names the product the event is for).
        /// Repeatable.
        #[arg(long = "field", value_name = "NOTIFY_FIELD")]
        fields: Vec<String>,
        /// Where to look (a GUI link).
        #[arg(long, value_name = "NOTIFY_LINK")]
        link: Option<String>,
        /// trigger | resolve. A resolve closes what the trigger of the same
        /// dedup key opened (PagerDuty, Opsgenie, Alertmanager, isvf);
        /// default: resolve for a kind ending in .resolved, .released,
        /// .recovered or .cleared, else trigger.
        #[arg(long, value_name = "NOTIFY_ACTION")]
        action: Option<String>,
        /// The dedup key (default `<source>.<stem>:<subject>`, e.g.
        /// `wfen.run:r7`).
        #[arg(long = "dedup-key", value_name = "NOTIFY_DEDUP_KEY")]
        dedup_key: Option<String>,
        /// Send to this channel, past the routes. Repeatable.
        #[arg(long = "channel", value_name = "NOTIFY_CHANNEL")]
        channels: Vec<String>,
        /// Also POST the event to this URL (an ad-hoc webhook — an alert
        /// rule's own target). Repeatable.
        #[arg(long = "webhook-url", value_name = "NOTIFY_WEBHOOK_URL")]
        webhook_urls: Vec<String>,
        /// Also mail it to this address, through the mail server of an smtp
        /// channel (`--mail-via`, else the first one). Repeatable.
        #[arg(long = "mail-to", value_name = "NOTIFY_MAIL_TO")]
        mail_to: Vec<String>,
        /// The smtp channel whose server `--mail-to` uses.
        #[arg(long = "mail-via", value_name = "NOTIFY_MAIL_VIA")]
        mail_via: Option<String>,
        /// JSON instead of text.
        #[arg(long)]
        json: bool,
        /// true = a DRY RUN: the notification rendered (event, title, text,
        /// severity, fields, action, dedup key) and where it would go — the
        /// routes that would take it and why the others would not, the
        /// channels, the ad-hoc webhooks and mail addresses — NOTHING sent,
        /// no throttle or incident state stored.
        #[arg(long = "dry-run", value_name = "DRY_RUN", num_args = 0..=1, default_missing_value = "true",
              action = clap::ArgAction::Set, default_value_t = false)]
        dry_run: bool,
    },
    /// Send a test notification to the channels or through a family's routes.
    ///
    /// A test notification: straight to the channels (every one, or the
    /// named ones), or — with --family and --event — through that family's
    /// effective routes (past their time window and throttle). Exit 1 when
    /// a delivery failed.
    Test {
        /// The channel to test. Repeatable; none = every channel.
        #[arg(long = "channel", value_name = "NOTIFY_CHANNEL")]
        channels: Vec<String>,
        /// The family whose effective routes the test goes through.
        #[arg(long, value_name = "NOTIFY_FAMILY")]
        family: Option<String>,
        /// The event to test (`run.failed`, or a full `wfen.run.failed`);
        /// needs --family.
        #[arg(long, value_name = "NOTIFY_EVENT", requires = "family")]
        event: Option<String>,
        /// info | warning | error | critical (default error).
        #[arg(long, value_name = "NOTIFY_SEVERITY", default_value = "error")]
        severity: String,
        /// A named fact for the route globs, KEY=VALUE. Repeatable.
        #[arg(long = "field", value_name = "NOTIFY_FIELD")]
        fields: Vec<String>,
        /// JSON instead of text.
        #[arg(long)]
        json: bool,
    },
    /// Show the notification routes in force for a family.
    ///
    /// The routes in force for a family: the defaults (layer ao), the
    /// product's and the family's own, each with its file and how it
    /// stands (own, inherited, forced, replaced, off); with --event, which
    /// routes would take that event now. Exit 1 when a file is wrong.
    Routes {
        /// The family (default ao: the defaults alone).
        #[arg(long, value_name = "NOTIFY_FAMILY", default_value = "ao")]
        family: String,
        /// The product layer between ao and the family (an event's
        /// `family` field: wfen running a prot card).
        #[arg(long, value_name = "NOTIFY_PRODUCT")]
        product: Option<String>,
        /// Read the family's routes from this file instead (a candidate
        /// to check before it is written).
        #[arg(long = "routes-file", value_name = "NOTIFY_ROUTES_FILE")]
        routes_file: Option<PathBuf>,
        /// Show which routes take this event (`run.failed` or
        /// `wfen.run.failed`) now.
        #[arg(long, value_name = "NOTIFY_EVENT")]
        event: Option<String>,
        /// The severity of the --event (default error).
        #[arg(long, value_name = "NOTIFY_SEVERITY", default_value = "error")]
        severity: String,
        /// A named fact of the --event, KEY=VALUE. Repeatable.
        #[arg(long = "field", value_name = "NOTIFY_FIELD")]
        fields: Vec<String>,
        /// JSON instead of text.
        #[arg(long)]
        json: bool,
    },
    /// The standard events a route names without a family, and the kinds
    /// the families raise for each.
    Events {
        /// JSON instead of text.
        #[arg(long)]
        json: bool,
    },
    /// List the configured channels, calendars and default routes.
    ///
    /// The configured channels (kind, where they deliver — never a secret),
    /// the calendars and the default routes, and what is wrong with the
    /// file.
    Channels {
        /// JSON instead of text.
        #[arg(long)]
        json: bool,
    },
}

fn main() -> ExitCode {
    let cli = command_spec::clap_bridge::parse_with_policy::<Cli>();
    match run(cli) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("aoex ntfr: {e}");
            ExitCode::from(2)
        }
    }
}

fn fields_into(mut ev: Event, fields: &[String]) -> Result<Event, String> {
    for f in fields {
        let (k, v) = f.split_once('=').ok_or_else(|| format!("--field {f}: KEY=VALUE"))?;
        ev = ev.field(k, v);
    }
    Ok(ev)
}

/// `run.failed` for family F → (F, run.failed); `wfen.run.failed` → (wfen, run.failed).
fn event_of(family: &str, event: &str) -> (String, String) {
    match event.split_once('.') {
        Some((f, k)) if f == family => (f.to_string(), k.to_string()),
        _ => (family.to_string(), event.to_string()),
    }
}

fn run(cli: Cli) -> Result<ExitCode, String> {
    let path = cli.notify_config.clone().unwrap_or_else(config_path);
    match cli.command {
        Top::Config { cmd: ConfigCmd::Show { json } } => config_show(&path, json),
        Top::Config { cmd: ConfigCmd::Migrate { dry_run, json } } => config_migrate(dry_run, json),
        Top::GenMan { out } => gen_man(&out).map(|_| ExitCode::SUCCESS),
        Top::GenSpecsCli { out } => gen_specs_cli(&out).map(|_| ExitCode::SUCCESS),
        Top::Notify(NotifyCmd::Channels { json }) => channels(&path, json),
        Top::Channel { cmd: ChannelCmd::Set { name, kind, set, json } } => {
            edit_entry(&path, "channel", &name, Some(&kind), &set, false).map(|what| said(&path, "channel", &name, what, json))
        }
        Top::Channel { cmd: ChannelCmd::Delete { name, json } } => {
            edit_entry(&path, "channel", &name, None, &[], true).map(|what| said(&path, "channel", &name, what, json))
        }
        Top::Calendar { cmd: CalendarCmd::Set { name, set, json } } => {
            edit_entry(&path, "calendar", &name, None, &set, false).map(|what| said(&path, "calendar", &name, what, json))
        }
        Top::Calendar { cmd: CalendarCmd::Delete { name, json } } => {
            edit_entry(&path, "calendar", &name, None, &[], true).map(|what| said(&path, "calendar", &name, what, json))
        }
        Top::Notify(NotifyCmd::Events { json }) => {
            if json {
                let v: Vec<Value> = STANDARD_EVENTS.iter().map(|(n, k, d)| json!({ "event": n, "kinds": k, "about": d })).collect();
                println!("{}", json!({ "events": v }));
            } else {
                for (n, k, d) in STANDARD_EVENTS {
                    println!("{n:<22} {:<40} {d}", k.join(", "));
                }
                println!("\nA route names them bare (every family) or with a family (`wfen.run.failed`); a family's own events by their names; globs work (`moni.problem.*`).");
            }
            Ok(ExitCode::SUCCESS)
        }
        Top::Notify(NotifyCmd::Routes { family, product, routes_file, event, severity, fields, json }) => {
            // NO CENTRAL FILE YET IS NOT AN ERROR (user 2026-10-31): showing
            // the routes reads an estate with no configuration as one with
            // no channels and no ao routes — the families' own route files
            // still show; a send or a test still needs the file
            let cfg = match Config::read(&path)? {
                Some(c) => c,
                None => {
                    eprintln!("{}: no notifier configuration yet — no channels and no ao routes (`aoex ntfr channels` shows the form)", path.display());
                    Config::default()
                }
            };
            routes(&cfg, &path, &family, product.as_deref(), routes_file.as_deref(), event.as_deref(), &severity, &fields, json)
        }
        Top::Notify(NotifyCmd::Test { channels, family: Some(family), event, severity, fields, json }) => {
            if !channels.is_empty() {
                return Err("--channel and --family: a test goes straight to channels, or through a family's routes".into());
            }
            let cfg = load(&path)?;
            let event = event.unwrap_or_else(|| "run.failed".into());
            let (source, kind) = event_of(&family, &event);
            let ev = Event::new(&source, &kind, Severity::parse(&severity)?, &format!("TEST {source}.{kind} through the routes of {family}"))
                .text("A test notification from `aoex ntfr test --family` — the effective route works.")
                .field("test", "yes");
            let ev = fields_into(ev, &fields)?;
            let eff = Effective::load(&cfg, &family, ev.fields.get("family").map(String::as_str))?;
            // a test opens nothing that must be closed: one dedup key of its own
            let ev = ev.dedup(&format!("ntfr.test:{}", ntfr_lib::now_rfc3339()));
            let d = eff.dispatch_at(&ev, chrono::Utc::now(), false);
            Ok(report_dispatch(&ev, &d.decisions, &d.deliveries, &d.problems, json))
        }
        Top::Notify(NotifyCmd::Test { channels, family: None, json, .. }) => {
            let cfg = load(&path)?;
            let names: Vec<String> = if channels.is_empty() { cfg.channel.keys().cloned().collect() } else { channels };
            if names.is_empty() {
                return Err(format!("{}: no channels configured", path.display()));
            }
            let ev = Event::new("ntfr", "test", Severity::Info, "AO notifier test")
                .text("A test notification from `aoex ntfr test` — this channel works.")
                .field("config", &path.display().to_string())
                .dedup(&format!("ntfr.test:{}", ntfr_lib::now_rfc3339()));
            Ok(report(&cfg.deliver(&ev, &names), json))
        }
        Top::Notify(NotifyCmd::Send { event, title, text, severity, fields, link, action, dedup_key, channels, webhook_urls, mail_to, mail_via, json, dry_run }) => {
            let (source, kind) = event.split_once('.').filter(|(s, k)| !s.is_empty() && !k.is_empty()).ok_or_else(|| format!("--event {event}: <source>.<kind>, e.g. wfen.run.failed"))?;
            let mut ev = Event::new(source, kind, Severity::parse(&severity)?, &title).text(&text);
            ev = fields_into(ev, &fields)?;
            if let Some(l) = &link {
                ev = ev.link(l);
            }
            if let Some(a) = &action {
                ev = ev.action(Action::parse(a)?);
            }
            if let Some(k) = &dedup_key {
                ev = ev.dedup(k);
            }
            let adhoc = !webhook_urls.is_empty() || !mail_to.is_empty();
            // THE DRY RUN: rendered, routed, nothing sent
            if dry_run {
                let cfg = Config::read(&path)?.unwrap_or_default();
                let decisions = if channels.is_empty() && !adhoc {
                    Effective::load(&cfg, &ev.source, ev.fields.get("family").map(String::as_str))?.preview(&ev, chrono::Utc::now())
                } else {
                    Vec::new()
                };
                let mut to: Vec<String> = decisions.iter().flat_map(|d| d.channels.clone()).collect();
                to.extend(channels.iter().cloned());
                to.dedup();
                let unknown: Vec<&String> = channels.iter().filter(|c| !cfg.channel.contains_key(*c)).collect();
                let doc = json!({
                    "dry_run": true,
                    "event": ev.name(), "title": ev.title, "text": ev.text, "severity": severity,
                    "action": ev.action.word(), "dedup_key": ev.dedup_key(), "fields": ev.fields,
                    "decisions": decisions_json(&decisions),
                    "channels": to, "unknown_channels": unknown, "webhook_urls": webhook_urls, "mail_to": mail_to,
                    "sent": false,
                });
                if json {
                    println!("{doc}");
                } else {
                    println!("DRY RUN — {} ({}): {}", ev.name(), severity, ev.title);
                    for d in &decisions {
                        println!("  route {:<24} {}", d.route, d.verdict);
                    }
                    println!("  would go to: {}", if to.is_empty() && webhook_urls.is_empty() && mail_to.is_empty() { "nowhere".to_string() } else { [to.clone(), webhook_urls.clone(), mail_to.clone()].concat().join(", ") });
                    for u in &unknown {
                        println!("  PROBLEM: no channel `{u}` in {}", path.display());
                    }
                    println!("  nothing sent");
                }
                return Ok(if unknown.is_empty() { ExitCode::SUCCESS } else { ExitCode::from(1) });
            }
            // ad-hoc targets need no file; the routes and named channels do
            let mut cfg = match Config::read(&path)? {
                Some(c) => c,
                None if adhoc && channels.is_empty() && mail_to.is_empty() => Config::default(),
                None => {
                    if channels.is_empty() && !adhoc {
                        return Ok(unrouted(&ev, &path, json, &[], &[]));
                    }
                    load(&path)?
                }
            };
            if channels.is_empty() && !adhoc {
                let eff = Effective::load(&cfg, &ev.source, ev.fields.get("family").map(String::as_str))?;
                let d = eff.dispatch(&ev);
                if d.deliveries.is_empty() {
                    return Ok(unrouted(&ev, &path, json, &d.decisions, &d.problems));
                }
                return Ok(report_dispatch(&ev, &d.decisions, &d.deliveries, &d.problems, json));
            }
            let mut names = channels;
            for (i, u) in webhook_urls.iter().enumerate() {
                let n = format!("webhook-url-{}", i + 1);
                cfg.channel.insert(n.clone(), ntfr_lib::Channel::Webhook(ntfr_lib::Webhook { url: u.clone(), token: None, hmac_secret: None, headers: Default::default(), timeout_secs: None, retries: None }));
                names.push(n);
            }
            if !mail_to.is_empty() {
                let via = match &mail_via {
                    Some(v) => cfg.channel.get(v).cloned().ok_or_else(|| format!("--mail-via {v}: no such channel"))?,
                    None => cfg.channel.values().find(|c| matches!(c, ntfr_lib::Channel::Smtp(_))).cloned().ok_or_else(|| format!("--mail-to needs an smtp channel in {} for its server", path.display()))?,
                };
                let ntfr_lib::Channel::Smtp(mut m) = via else { return Err("--mail-via names a channel that is not smtp".into()) };
                m.to = mail_to.clone();
                cfg.channel.insert("mail-to".into(), ntfr_lib::Channel::Smtp(m));
                names.push("mail-to".into());
            }
            // named channels keep their state too (an isvf incident's id)
            let st_path = ntfr_lib::state::path();
            let stateful = names.iter().any(|n| matches!(cfg.channel.get(n), Some(ntfr_lib::Channel::Isvf(_)) | Some(ntfr_lib::Channel::Alertmanager(_))));
            let ds = if stateful {
                let (ds, _) = ntfr_lib::state::with(&st_path, chrono::Utc::now().timestamp(), |st| cfg.deliver_with(&ev, &names, st));
                ds
            } else {
                cfg.deliver(&ev, &names)
            };
            Ok(report(&ds, json))
        }
    }
}

/// Nothing delivered: said, exit 0 (a problem in a family file is said too).
fn unrouted(ev: &Event, path: &Path, json: bool, decisions: &[Decision], problems: &[String]) -> ExitCode {
    if json {
        println!("{}", json!({ "event": ev.name(), "delivered": [], "routed": !decisions.is_empty(), "decisions": decisions_json(decisions), "problems": problems, "ok": true }));
    } else {
        if decisions.is_empty() {
            println!("{}: no route sends it anywhere ({})", ev.name(), path.display());
        } else {
            for d in decisions {
                println!("route {:<24} {}", d.route, d.verdict);
            }
            println!("{}: nothing sent", ev.name());
        }
        for p in problems {
            println!("PROBLEM: {p}");
        }
    }
    ExitCode::SUCCESS
}

fn decisions_json(ds: &[Decision]) -> Vec<Value> {
    ds.iter().map(|d| json!({ "route": d.route, "file": d.file.as_ref().map(|p| p.display().to_string()), "verdict": d.verdict, "channels": d.channels })).collect()
}

fn load(path: &Path) -> Result<Config, String> {
    Config::read(path)?.ok_or_else(|| format!("{}: no notifier configuration — write it (channels and routes; `aoex ntfr channels` shows the form)", path.display()))
}

fn report(ds: &[Delivery], json: bool) -> ExitCode {
    let ok = ds.iter().all(|d| d.ok);
    if json {
        let v: Vec<_> = ds.iter().map(|d| json!({ "channel": d.channel, "kind": d.kind, "ok": d.ok, "detail": d.detail })).collect();
        println!("{}", json!({ "delivered": v, "ok": ok }));
    } else {
        for d in ds {
            println!("{:<16} {:<12} {}  {}", d.channel, d.kind, if d.ok { "ok    " } else { "FAILED" }, d.detail);
        }
    }
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

fn report_dispatch(ev: &Event, decisions: &[Decision], ds: &[Delivery], problems: &[String], json: bool) -> ExitCode {
    let ok = ds.iter().all(|d| d.ok);
    if json {
        let v: Vec<_> = ds.iter().map(|d| json!({ "channel": d.channel, "kind": d.kind, "ok": d.ok, "detail": d.detail })).collect();
        println!("{}", json!({ "event": ev.name(), "action": ev.action.word(), "dedup_key": ev.dedup_key(), "delivered": v, "decisions": decisions_json(decisions), "problems": problems, "ok": ok }));
    } else {
        for d in decisions {
            println!("route {:<24} {:<10} {}", d.route, d.verdict, d.channels.join(", "));
        }
        for d in ds {
            println!("{:<16} {:<12} {}  {}", d.channel, d.kind, if d.ok { "ok    " } else { "FAILED" }, d.detail);
        }
        for p in problems {
            println!("PROBLEM: {p}");
        }
    }
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

#[allow(clippy::too_many_arguments)]
fn routes(cfg: &Config, path: &Path, family: &str, product: Option<&str>, routes_file: Option<&Path>, event: Option<&str>, severity: &str, fields: &[String], json: bool) -> Result<ExitCode, String> {
    let mut eff = Effective::load(cfg, family, product)?;
    if let Some(f) = routes_file {
        // a candidate for the family's file: checked, put in the family's place
        let text = std::fs::read_to_string(f).map_err(|e| format!("{}: {e}", f.display()))?;
        let (fr, probs) = match FamilyRoutes::parse(&text, &path.display().to_string()) {
            Ok(fr) => {
                let p = ntfr_lib::routes::check_routes(&fr.route, family, cfg);
                (fr, p)
            }
            Err(e) => (FamilyRoutes::default(), vec![e]),
        };
        eff.problems.retain(|p| !p.starts_with(&family_routes_path(path, family).display().to_string()));
        if !probs.is_empty() {
            eff.problems.push(format!("{}: {}", f.display(), probs.join("; ")));
        }
        eff.layers.retain(|l| l.family != family || ntfr_lib::is_defaults(family));
        if !ntfr_lib::is_defaults(family) {
            eff.layers.push(Layer { family: family.into(), role: "family", path: Some(f.to_path_buf()), routes: fr.route });
        }
    }
    let mut problems = cfg.problems();
    problems.extend(eff.problems.clone());
    let list = eff.routes();
    let own_path = if ntfr_lib::is_defaults(family) { path.to_path_buf() } else { family_routes_path(path, family) };
    let decisions = match event {
        Some(e) => {
            let (s, k) = event_of(family, e);
            let ev = fields_into(Event::new(&s, &k, Severity::parse(severity)?, "probe"), fields)?;
            let mut st = ntfr_lib::State::read(&eff.state_path);
            Some((ev.name(), eff.decide(&ev, chrono::Utc::now(), &mut st, true)))
        }
        None => None,
    };
    if json {
        let rows: Vec<Value> = list.iter().map(route_json).collect();
        let layers: Vec<Value> = eff.layers.iter().map(|l| json!({ "family": l.family, "role": l.role, "file": l.path.as_ref().map(|p| p.display().to_string()), "routes": l.routes.len() })).collect();
        let channels: Vec<Value> = cfg.channel.iter().map(|(n, c)| json!({ "channel": n, "kind": c.kind(), "target": c.target() })).collect();
        let mut v = json!({
            "family": family, "product": product, "config": path.display().to_string(), "family_file": own_path.display().to_string(),
            "family_file_exists": own_path.is_file(), "layers": layers, "routes": rows, "channels": channels,
            "calendars": cfg.calendar.keys().collect::<Vec<_>>(), "problems": problems,
        });
        if let Some((name, d)) = &decisions {
            v["event"] = json!(name);
            v["decisions"] = json!(decisions_json(d));
        }
        println!("{v}");
    } else {
        println!("routes of {family}{} — defaults {} · own {}{}", product.map(|p| format!(" (product {p})")).unwrap_or_default(), path.display(), own_path.display(), if own_path.is_file() || ntfr_lib::is_defaults(family) { "" } else { " (none)" });
        if list.is_empty() {
            println!("  no routes — nothing is sent");
        }
        for r in &list {
            let x = &r.route;
            let mut sel = vec![format!("{} ≥ {}", x.events.join(","), x.min_severity.word())];
            for (k, v) in [("runs", &x.runs), ("commands", &x.commands), ("cards", &x.cards)] {
                if !v.is_empty() {
                    sel.push(format!("{k} {}", v.join(",")));
                }
            }
            if x.when != ntfr_lib::When::Always {
                sel.push(format!("{} ({})", x.when.word(), x.calendar.as_deref().unwrap_or("office")));
            }
            if let Some(t) = &x.throttle {
                sel.push(format!("throttle {t}"));
            }
            println!("  {:<28} {:<20} {} → {}", r.label(), r.status.word(), sel.join(" · "), x.channels.join(", "));
        }
        if let Some((name, d)) = &decisions {
            println!("{name} now:");
            if d.is_empty() {
                println!("  no route takes it");
            }
            for d in d {
                println!("  {:<28} {:<10} {}", d.route, d.verdict, d.channels.join(", "));
            }
        }
        for p in &problems {
            println!("  PROBLEM: {p}");
        }
    }
    Ok(if problems.is_empty() { ExitCode::SUCCESS } else { ExitCode::from(1) })
}

fn route_json(r: &EffectiveRoute) -> Value {
    let x = &r.route;
    json!({
        "route": r.label(), "name": x.name, "family": r.family, "file": r.path.as_ref().map(|p| p.display().to_string()),
        "status": r.status.word(), "active": r.status.active(), "events": x.events, "min_severity": x.min_severity.word(),
        "runs": x.runs, "commands": x.commands, "cards": x.cards, "when": x.when.word(), "calendar": x.calendar,
        "throttle": x.throttle, "throttle_key": x.throttle_key, "forced": x.forced, "channels": x.channels,
    })
}

const EXAMPLE: &str = r#"# $AO_HOME/config/ntfr/notify.toml — secrets by reference (env:NAME | file:PATH)
[channel.ops-mail]
kind = "smtp"                  # smtp | webhook | slack | teams | mattermost | matrix | pagerduty | opsgenie
host = "mail.example.com"      #   | alertmanager | twilio | sns | ntfy | gotify | syslog | isvf
port = 587
tls = "starttls"               # none | starttls | tls
from = "ao@example.com"
to = ["ops@example.com"]
username = "ao"
password = "file:$AO_HOME/config/ntfr/smtp.secret"

[channel.ops-chat]
kind = "slack"
url = "env:AO_NOTIFY_SLACK_URL"

[calendar.office]
timezone = "Europe/Berlin"
days = ["mon-fri"]
hours = "08:00-18:00"

[[route]]
name = "failures"
events = ["run.failed", "run.held", "sla.breach"]
min_severity = "warning"
throttle = "5m"
channels = ["ops-mail", "ops-chat"]

# a family's own routes: $AO_HOME/config/<family>/notify.toml (routes only)
"#;

/// One field's value: a TOML number, boolean or array as such, else text.
fn toml_value(v: &str) -> toml_edit::Item {
    let t = v.trim();
    if let Ok(doc) = format!("x = {t}").parse::<toml_edit::DocumentMut>() {
        if let Some(item) = doc.get("x") {
            if !item.is_str() {
                return item.clone();
            }
        }
    }
    toml_edit::value(v)
}

/// EDIT ONE ENTRY of the notifier's file (`[channel.<name>]`,
/// `[calendar.<name>]`) in place — comments and the rest kept. The result is
/// checked as the notifier reads it (a plain secret, a route to a channel
/// or calendar that is gone: refused, nothing written). Says what was done.
fn edit_entry(path: &Path, table: &str, name: &str, kind: Option<&str>, set: &[String], delete: bool) -> Result<&'static str, String> {
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Err(format!("--name {name:?}: letters, digits, - and _"));
    }
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    let mut doc: toml_edit::DocumentMut = text.parse().map_err(|e| format!("{}: {e}", path.display()))?;
    let what;
    if delete {
        let gone = doc.get_mut(table).and_then(|t| t.as_table_like_mut()).and_then(|t| t.remove(name));
        if gone.is_none() {
            return Err(format!("{}: no {table} {name}", path.display()));
        }
        what = "deleted";
    } else {
        if !doc.contains_key(table) {
            let mut t = toml_edit::Table::new();
            t.set_implicit(true);
            doc.insert(table, toml_edit::Item::Table(t));
        }
        let parent = doc[table].as_table_mut().ok_or_else(|| format!("{}: `{table}` is not a table", path.display()))?;
        let existed = parent.contains_key(name);
        let kind = kind.unwrap_or("").trim();
        let replace = existed && !kind.is_empty() && parent[name].get("kind").and_then(|k| k.as_str()) != Some(kind);
        if !existed || replace {
            if table == "channel" && kind.is_empty() {
                return Err(format!("channel {name} is new: --kind names what it is ({})", ntfr_lib::channels::KINDS));
            }
            parent.insert(name, toml_edit::Item::Table(toml_edit::Table::new()));
        }
        let entry = parent[name].as_table_mut().ok_or_else(|| format!("{table} {name} is not a table"))?;
        if !kind.is_empty() {
            entry.insert("kind", toml_edit::value(kind));
        }
        for kv in set {
            let (k, v) = kv.split_once('=').ok_or_else(|| format!("--set {kv}: KEY=VALUE"))?;
            let k = k.trim();
            if k.is_empty() || k == "kind" {
                return Err(format!("--set {kv}: a field name (the kind is --kind)"));
            }
            entry.insert(k, toml_value(v));
        }
        what = if existed && !replace { "changed" } else { "created" };
    }
    let out = doc.to_string();
    Config::parse(&out).map_err(|e| format!("not written — {table} {name}: {e}"))?;
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let tmp = path.with_extension(format!("toml.{}", std::process::id()));
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        use std::io::Write as _;
        let mut f = std::fs::OpenOptions::new().create(true).truncate(true).write(true).mode(0o640).open(&tmp).map_err(|e| format!("{}: {e}", tmp.display()))?;
        f.write_all(out.as_bytes()).map_err(|e| format!("{}: {e}", tmp.display()))?;
    }
    std::fs::rename(&tmp, path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(what)
}

fn said(path: &Path, table: &str, name: &str, what: &str, json: bool) -> ExitCode {
    if json {
        println!("{}", json!({ "config": path.display().to_string(), table: name, "done": what }));
    } else {
        println!("{table} {name} {what} in {}", path.display());
    }
    ExitCode::SUCCESS
}

fn channels(path: &Path, json: bool) -> Result<ExitCode, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if json {
                println!("{}", json!({ "config": path.display().to_string(), "exists": false, "channels": [], "routes": [], "calendars": [] }));
            } else {
                println!("{}: none — no channels; nothing is sent.\n\n{EXAMPLE}", path.display());
            }
            return Ok(ExitCode::SUCCESS);
        }
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    // read without the refusal, to SHOW what is wrong
    let cfg = Config::parse_unchecked(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    let problems = cfg.problems();
    let notes = cfg.notes();
    if json {
        let chans: Vec<_> = cfg
            .channel
            .iter()
            .map(|(n, c)| json!({ "channel": n, "kind": c.kind(), "target": c.target(), "resolves": c.resolves(), "routes": routes_of(&cfg, n) }))
            .collect();
        let routes: Vec<_> = cfg.route.iter().enumerate().map(|(i, r)| json!({ "route": r.label(i), "events": r.events, "min_severity": r.min_severity.word(), "channels": r.channels, "forced": r.forced })).collect();
        println!("{}", json!({ "config": path.display().to_string(), "exists": true, "channels": chans, "routes": routes, "calendars": cfg.calendar.keys().collect::<Vec<_>>(), "problems": problems, "notes": notes }));
    } else {
        println!("{}", path.display());
        if cfg.channel.is_empty() {
            println!("  no channels");
        }
        for (n, c) in &cfg.channel {
            println!("  {n:<16} {:<12} {}", c.kind(), c.target());
        }
        for (n, c) in &cfg.calendar {
            println!("  calendar {n:<10} {} {} {}", c.timezone.as_deref().unwrap_or("UTC"), if c.days.is_empty() { "mon-fri".into() } else { c.days.join(",") }, c.hours_text());
        }
        for (i, r) in cfg.route.iter().enumerate() {
            println!("  route {} {} (≥ {}) → {}{}", r.label(i), r.events.join(", "), r.min_severity.word(), r.channels.join(", "), if r.forced { " [forced]" } else { "" });
        }
        for p in &problems {
            println!("  PROBLEM: {p}");
        }
        for n in &notes {
            println!("  NOTE: {n}");
        }
    }
    Ok(if problems.is_empty() { ExitCode::SUCCESS } else { ExitCode::from(1) })
}

fn routes_of(cfg: &Config, ch: &str) -> Vec<String> {
    cfg.route.iter().filter(|r| r.channels.iter().any(|c| c == ch)).map(|r| r.events.join(",")).collect()
}

fn gen_specs_cli(out: &Path) -> Result<(), String> {
    use clap::CommandFactory;
    let cmd = command_spec::clap_bridge::with_policy(Cli::command(), "ntfr");
    let spec = command_spec::clap_bridge::dump(&cmd, "ntfr", "aoex-ntfr", false);
    let head = "\
# `ntfr` — CLI surface spec: the valid commands at every level (a
# level's children live under its `commands:` wrapper) and every
# parameter (help/type/default/env/possible values).
# Generated by the binary's gen-specs-cli verb from the live clap tree —
# the Rust source stays the single definition. Regenerate after any CLI
# surface change (like gen-man).
";
    let yaml = spec.to_spec_yaml().map_err(|e| e.to_string())?;
    let yaml = command_spec::stamp_kind_markers(&yaml, &[], &[]);
    if let Some(parent) = out.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(out, format!("{head}{yaml}")).map_err(|e| e.to_string())?;
    println!("wrote {}", out.display());
    Ok(())
}

fn gen_man(out: &Path) -> Result<(), String> {
    use clap::CommandFactory;
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    fn write(cmd: &clap::Command, name: &str, out: &Path) -> Result<(), String> {
        let mut buf = Vec::new();
        clap_mangen::Man::new(cmd.clone().name(name.to_string())).render(&mut buf).map_err(|e| e.to_string())?;
        std::fs::write(out.join(format!("{name}.1")), buf).map_err(|e| e.to_string())?;
        for sub in cmd.get_subcommands().filter(|s| !s.is_hide_set()) {
            write(sub, &format!("{name}-{}", sub.get_name()), out)?;
        }
        Ok(())
    }
    write(&command_spec::clap_bridge::with_policy(Cli::command(), "ntfr"), "aoex-ntfr", out)
}

/// `aoex ntfr config show`: where the central file is read from now.
fn config_show(path: &Path, json: bool) -> Result<ExitCode, String> {
    let new = default_config_path();
    let old = legacy_config_path();
    let due = !new.exists() && old.is_file();
    if json {
        println!("{}", json!({ "config": path.display().to_string(), "new": new.display().to_string(), "new_exists": new.is_file(),
            "old": old.display().to_string(), "old_exists": old.is_file(), "migration_due": due,
            "state": ntfr_lib::state::path().display().to_string() }));
    } else {
        println!("in force  {}", path.display());
        println!("new place {}{}", new.display(), if new.is_file() { "" } else { " (none)" });
        println!("old place {}{}", old.display(), if old.is_file() { "" } else { " (none)" });
        println!("state     {}", ntfr_lib::state::path().display());
        if due {
            println!("the old place is read — `aoex ntfr config migrate` copies it to the new one");
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// One copy of `aoex ntfr config migrate`: (what, from, to, done).
fn migrate_one(what: &str, from: &Path, to: &Path, dry_run: bool) -> Result<(String, String), String> {
    if !from.is_file() {
        return Ok(("nothing".into(), format!("{what}: no old file {}", from.display())));
    }
    let src = std::fs::read(from).map_err(|e| format!("{}: {e}", from.display()))?;
    if to.exists() {
        let dst = std::fs::read(to).map_err(|e| format!("{}: {e}", to.display()))?;
        if dst == src {
            return Ok(("same".into(), format!("{what}: {} is already a copy of {}", to.display(), from.display())));
        }
        return Err(format!("{what}: {} exists and differs from {} — merge them by hand (the notifier reads the new one)", to.display(), from.display()));
    }
    if dry_run {
        return Ok(("would-copy".into(), format!("{what}: would copy {} → {}", from.display(), to.display())));
    }
    if let Some(d) = to.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    std::fs::write(to, &src).map_err(|e| format!("{}: {e}", to.display()))?;
    // the same mode as the old file (a central file names secrets by reference; keep it private)
    if let Ok(m) = std::fs::metadata(from) {
        let _ = std::fs::set_permissions(to, m.permissions());
    }
    Ok(("copied".into(), format!("{what}: copied {} → {} (the old file is kept)", from.display(), to.display())))
}

/// `aoex ntfr config migrate`: the central file and the state, from family
/// ao's old places to ntfr's — explicitly, once; never a silent rewrite.
fn config_migrate(dry_run: bool, json: bool) -> Result<ExitCode, String> {
    if std::env::var_os("AO_NOTIFY_CONFIG").is_some_and(|v| !v.is_empty()) {
        return Err("AO_NOTIFY_CONFIG names the central file — there is no default place to migrate".into());
    }
    let items = [
        ("config", legacy_config_path(), default_config_path()),
        ("state", ntfr_lib::state::legacy_path(), ntfr_lib::state::default_path()),
    ];
    let mut rows = Vec::new();
    for (what, from, to) in &items {
        let (done, say) = migrate_one(what, from, to, dry_run)?;
        rows.push((what.to_string(), from.clone(), to.clone(), done, say));
    }
    if json {
        let v: Vec<Value> = rows.iter().map(|(w, f, t, d, _)| json!({ "what": w, "from": f.display().to_string(), "to": t.display().to_string(), "done": d })).collect();
        println!("{}", json!({ "dry_run": dry_run, "items": v }));
    } else {
        for (_, _, _, _, say) in &rows {
            println!("{say}");
        }
    }
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channels_and_calendars_are_edited_in_place() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("ntfr/notify.toml");
        // a new channel needs its kind
        assert!(edit_entry(&f, "channel", "ops", None, &["url=http://x".into()], false).is_err());
        assert_eq!(edit_entry(&f, "channel", "ops", Some("webhook"), &["url=http://127.0.0.1:9/hook".into()], false).unwrap(), "created");
        // a plain secret is refused, nothing written
        let before = std::fs::read_to_string(&f).unwrap();
        let e = edit_entry(&f, "channel", "ops", None, &["token=s3cret".into()], false).unwrap_err();
        assert!(e.contains("by reference"), "{e}");
        assert_eq!(std::fs::read_to_string(&f).unwrap(), before);
        assert_eq!(edit_entry(&f, "channel", "ops", None, &["token=env:OPS_TOKEN".into(), "timeout_secs=5".into()], false).unwrap(), "changed");
        // comments survive an edit
        std::fs::write(&f, format!("# the estate's channels\n{}", std::fs::read_to_string(&f).unwrap())).unwrap();
        assert_eq!(edit_entry(&f, "calendar", "office", None, &["timezone=Europe/Berlin".into(), "days=[\"mon-fri\"]".into(), "hours=08:00-18:00".into()], false).unwrap(), "created");
        let text = std::fs::read_to_string(&f).unwrap();
        assert!(text.starts_with("# the estate's channels"), "{text}");
        let cfg = Config::parse(&text).unwrap();
        assert_eq!(cfg.channel["ops"].kind(), "webhook");
        assert_eq!(cfg.calendar["office"].days, vec!["mon-fri".to_string()]);
        // a route naming the channel: its delete is refused
        std::fs::write(&f, format!("{text}\n[[route]]\nevents = [\"*\"]\nchannels = [\"ops\"]\n")).unwrap();
        assert!(edit_entry(&f, "channel", "ops", None, &[], true).is_err());
        assert_eq!(edit_entry(&f, "calendar", "office", None, &[], true).unwrap(), "deleted");
        assert!(edit_entry(&f, "calendar", "office", None, &[], true).is_err(), "gone already");
    }
}
