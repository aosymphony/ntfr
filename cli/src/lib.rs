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
//! - `aoex ntfr list tickets`, `aoex ntfr sync tickets` — the open tickets in
//!   the service desks, and their state read back (ntfr.enterprise);
//! - `aoex ntfr show config` — where the central file and the state are.

mod contact_cmd;
mod duty;
mod hush;
mod inbound;
mod people;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use ntfr_lib::routes::{Decision, EffectiveRoute, FamilyRoutes, Layer};
use ntfr_lib::{config_path, default_config_path, family_routes_path, Action, Config, Delivery, Effective, Event, Severity, STANDARD_EVENTS};
use clap::{Parser, Subcommand};
use serde_json::{json, Value};

/// The shared notifier every family hands its notifications to — mail,
/// webhook, chat (Slack, Teams, Mattermost, Matrix), on-call (PagerDuty,
/// Opsgenie/JSM, Alertmanager), SMS (Twilio, AWS SNS), push (ntfy, Gotify),
/// syslog/CEF, SNMP traps, and tickets in a service desk. Channels and the default routes live in
/// `$AO_HOME/config/ntfr/notify.toml` (AO_NOTIFY_CONFIG names another
/// file), a family's own routes in `$AO_HOME/config/<family>/notify.toml`.
#[derive(Parser)]
#[command(name = "aoex-ntfr", bin_name = "aoex ntfr", version, disable_help_subcommand = true)]
struct Cli {
    /// The notifier's central configuration file (default
    /// `$AO_HOME/config/ntfr/notify.toml`).
    #[arg(long, global = true, env = "AO_NOTIFY_CONFIG", value_name = "NOTIFY_CONFIG")]
    notify_config: Option<PathBuf>,
    #[command(subcommand)]
    command: Top,
}

#[derive(Subcommand)]
enum Top {
    #[command(flatten)]
    Notify(NotifyCmd),
    /// Show: config (the notifier's configuration file: its place).
    Show {
        #[command(subcommand)]
        cmd: ShowCmd,
    },
    /// List: tickets (the open tickets in the service desks).
    List {
        #[command(subcommand)]
        cmd: ListCmd,
    },
    /// Sync: tickets (read back what a service desk made of the open alerts), acknowledgements (read back from PagerDuty, Opsgenie, Splunk On-Call, Alertmanager).
    Sync {
        #[command(subcommand)]
        cmd: SyncCmd,
    },
    /// Receive: alerts (a third party's alerts from a file or stdin, into the routes).
    Receive {
        #[command(subcommand)]
        cmd: ReceiveCmd,
    },
    /// Run the listener for alert intake and acknowledge links (switched on only on the USER's decision).
    ///
    /// Answers on the loopback (default 127.0.0.1:7894; the front door
    /// proxies to it): `POST /intake/<name>` takes a third party's alerts
    /// (`Authorization: Bearer <the intake's key>`) into the routes, rotas
    /// and escalation; `GET /ack?t=TOKEN` shows what a signed acknowledge
    /// link acknowledges and its `POST` acknowledges it; `GET /healthz`.
    /// The configuration is read again for every request. Refused: an
    /// address that is not the loopback, a configuration with no
    /// `[intake.<name>]` and no `[acklink]`. Not started by any install: the
    /// unit `ao-ntfr-serve.service` is shipped, not enabled.
    Serve {
        /// The loopback address and port to listen on.
        #[arg(long, value_name = "LISTEN", default_value = inbound::LISTEN)]
        listen: String,
        /// Stop after this many requests (a test); 0 = never.
        #[arg(long = "max-requests", value_name = "MAX_REQUESTS", default_value_t = 0)]
        max_requests: u64,
        /// Write the port listened on into this file (port 0: a free one); empty = none.
        #[arg(long = "port-file", value_name = "LISTEN_PORT_FILE")]
        port_file: Option<PathBuf>,
    },
    /// Deliver: digests (the gathered events of a digest or group route, as one message each).
    Deliver {
        #[command(subcommand)]
        cmd: hush::DeliverCmd,
    },
    /// Add: override (a stand-in in an on-call rota for a while), silence (events held back for a while).
    Add {
        #[command(subcommand)]
        cmd: duty::AddCmd,
    },
    /// Remove: override (a stand-in taken out of its rota), silence (taken out: its events are sent again).
    Remove {
        #[command(subcommand)]
        cmd: duty::RemoveCmd,
    },
    /// Acknowledge: notice (stop the escalation of a notification), link (a signed acknowledge link).
    Acknowledge {
        #[command(subcommand)]
        cmd: AckCmd,
    },
    /// Escalate: notices (tell the next level of the notices nobody acknowledged).
    Escalate {
        #[command(subcommand)]
        cmd: EscalateCmd,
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
enum ShowCmd {
    /// Where the central file and the state file are read from.
    Config {
        /// The form of the answer: text or json.
        #[arg(long = "output", value_name = "OUTPUT", default_value = "text", action = clap::ArgAction::Set, value_parser = crate::output_json())]
        json: bool,
    },
    /// Who is on duty: the person each rota names now (or at --at), and why.
    #[command(name = "on-call")]
    OnCall {
        /// The rota; empty = every rota.
        #[arg(long, value_name = "NOTIFY_ROTA")]
        rota: Option<String>,
        /// The moment asked about (RFC 3339); empty = now.
        #[arg(long, value_name = "AT")]
        at: Option<String>,
        /// The form of the answer: text or json.
        #[arg(long = "output", value_name = "OUTPUT", default_value = "text", action = clap::ArgAction::Set, value_parser = crate::output_json())]
        json: bool,
    },
}

#[derive(Subcommand)]
enum AckCmd {
    /// Acknowledge the open notices of a dedup key: their escalation stops.
    ///
    /// Every open notice of the dedup key (every escalation policy) is
    /// marked acknowledged with who and when; the next levels are not told.
    /// Exit 1 when no open notice has the key.
    Notice {
        /// The notification's dedup key (`moni.problem:disk/h1`; `aoex ntfr list notices` shows them).
        #[arg(long = "dedup-key", value_name = "DEDUP_KEY")]
        dedup_key: String,
        /// Who acknowledges; empty = the calling account.
        #[arg(long, value_name = "BY")]
        by: Option<String>,
        /// A comment kept with the acknowledgement; empty = none.
        #[arg(long, value_name = "COMMENT", default_value = "")]
        comment: String,
        /// The form of the answer: text or json.
        #[arg(long = "output", value_name = "OUTPUT", default_value = "text", action = clap::ArgAction::Set, value_parser = crate::output_json())]
        json: bool,
    },
    /// Acknowledge what a signed acknowledge link names: its escalation stops.
    ///
    /// The token of a link the notifier put into a message (`[acklink]`):
    /// its signature and its time are checked, then every open notice of
    /// its dedup key is acknowledged — by the person the link was made for,
    /// or --by. Exit 1 when no open notice has the key, 2 when the token
    /// does not hold.
    Link {
        /// The token (`t=` of the link).
        #[arg(long, value_name = "ACK_TOKEN")]
        token: String,
        /// Who acknowledges; empty = the person the link names.
        #[arg(long, value_name = "BY")]
        by: Option<String>,
        /// A comment kept with the acknowledgement; empty = none.
        #[arg(long, value_name = "COMMENT", default_value = "")]
        comment: String,
        /// true = a DRY RUN: the token checked and the notices shown — nothing acknowledged.
        #[arg(long = "dry-run", value_name = "DRY_RUN", num_args = 0..=1, default_missing_value = "true",
              action = clap::ArgAction::Set, default_value_t = false)]
        dry_run: bool,
        /// The form of the answer: text or json.
        #[arg(long = "output", value_name = "OUTPUT", default_value = "text", action = clap::ArgAction::Set, value_parser = crate::output_json())]
        json: bool,
    },
}

#[derive(Subcommand)]
enum ReceiveCmd {
    /// Take a third party's alerts into the routes: Alertmanager webhook, JSON, a mail.
    ///
    /// Reads one message of the intake's format (`[intake.<name>]`:
    /// alertmanager | json | mail) from --file (`-` = stdin: a mail
    /// server's pipe) and sends each event it holds where the routes of the
    /// intake's source send it — the same routes, rotas, escalation,
    /// silences and templates as AO's own events. Exit 1 when a delivery
    /// failed, 2 when the message cannot be read.
    Alerts {
        /// The intake (`[intake.<name>]` of the configuration).
        #[arg(long, value_name = "NOTIFY_INTAKE")]
        intake: String,
        /// The message; `-` = stdin.
        #[arg(long, value_name = "FILE", default_value = "-")]
        file: PathBuf,
        /// true = a DRY RUN: the events read and where they would go — nothing sent, nothing kept.
        #[arg(long = "dry-run", value_name = "DRY_RUN", num_args = 0..=1, default_missing_value = "true",
              action = clap::ArgAction::Set, default_value_t = false)]
        dry_run: bool,
        /// The form of the answer: text or json.
        #[arg(long = "output", value_name = "OUTPUT", default_value = "text", action = clap::ArgAction::Set, value_parser = crate::output_json())]
        json: bool,
    },
}

#[derive(Subcommand)]
enum EscalateCmd {
    /// Tell the next level of every notice nobody acknowledged in time.
    ///
    /// For every open, unacknowledged notice whose next level's `after` has
    /// passed since it opened: that level is told (the person on duty in its
    /// rota, or its channels), once. Run it on a schedule (every minute).
    /// Exit 1 when a level could not be told.
    Notices {
        /// true = a DRY RUN: the levels due are shown — nothing sent, nothing kept.
        #[arg(long = "dry-run", value_name = "DRY_RUN", num_args = 0..=1, default_missing_value = "true",
              action = clap::ArgAction::Set, default_value_t = false)]
        dry_run: bool,
        /// The form of the answer: text or json.
        #[arg(long = "output", value_name = "OUTPUT", default_value = "text", action = clap::ArgAction::Set, value_parser = crate::output_json())]
        json: bool,
    },
}

#[derive(Subcommand)]
enum ListCmd {
    /// The delivery log: one line per delivery — when, the event, the route, the channel, ok or why it failed.
    ///
    /// Read from the log the notifier keeps beside its state
    /// (`$AO_DATA/state/ntfr/deliveries/`, one file per day, AO_NOTIFY_LOG
    /// names another directory, AO_NOTIFY_LOG_DAYS how many days are kept);
    /// a fallback delivery names the channel it stood in for, an
    /// escalation's the policy, the level and the person.
    Deliveries {
        /// Only this channel's; empty = every channel.
        #[arg(long = "channel", value_name = "NOTIFY_CHANNEL")]
        channel: Option<String>,
        /// true = only the failed deliveries.
        #[arg(long, value_name = "FAILED", action = clap::ArgAction::Set, default_value_t = false)]
        failed: bool,
        /// How far back (`30m`, `24h`, `7d`).
        #[arg(long, value_name = "SINCE", default_value = "24h")]
        since: String,
        /// At most this many, the newest.
        #[arg(long, value_name = "LIMIT", default_value_t = 100)]
        limit: usize,
        /// The form of the answer: text or json.
        #[arg(long = "output", value_name = "OUTPUT", default_value = "text", action = clap::ArgAction::Set, value_parser = crate::output_json())]
        json: bool,
    },
    /// The channels whose last deliveries failed: since when, how often in a row, why.
    ///
    /// A channel that failed AO_NOTIFY_FAILING_AFTER times in a row (default
    /// 3) KEEPS FAILING — moni's platform watch opens the problem
    /// `ntfr-channel-failing@<channel>` for it; its next good delivery ends it.
    #[command(name = "failing-channels")]
    FailingChannels {
        /// The form of the answer: text or json.
        #[arg(long = "output", value_name = "OUTPUT", default_value = "text", action = clap::ArgAction::Set, value_parser = crate::output_json())]
        json: bool,
    },
    /// The stand-ins of the on-call rotas: who, for which rota, from when to when.
    Overrides {
        /// Only this rota's; empty = every rota.
        #[arg(long, value_name = "ROTA")]
        rota: Option<String>,
        /// JSON instead of text.
        #[arg(long)]
        json: bool,
    },
    /// The people's contact rules and quiet hours, from the file and kept by command.
    #[command(name = "contact-rules")]
    ContactRules {
        /// Only this person's; empty = everyone's.
        #[arg(long, value_name = "PERSON")]
        person: Option<String>,
        /// The form of the answer: text or json.
        #[arg(long = "output", value_name = "OUTPUT", default_value = "text", action = clap::ArgAction::Set, value_parser = crate::output_json())]
        json: bool,
    },
    /// The silences: what they hold back, from when to when, active, planned or ended.
    Silences {
        /// true = the ended ones too (kept 30 days).
        #[arg(long, value_name = "ALL", action = clap::ArgAction::Set, default_value_t = false)]
        all: bool,
        /// The form of the answer: text or json.
        #[arg(long = "output", value_name = "OUTPUT", default_value = "text", action = clap::ArgAction::Set, value_parser = crate::output_json())]
        json: bool,
    },
    /// The notices under an escalation policy: the level told, the person, acknowledged by whom.
    Notices {
        /// true = the resolved ones too (kept a week).
        #[arg(long, value_name = "ALL", action = clap::ArgAction::Set, default_value_t = false)]
        all: bool,
        /// The form of the answer: text or json.
        #[arg(long = "output", value_name = "OUTPUT", default_value = "text", action = clap::ArgAction::Set, value_parser = crate::output_json())]
        json: bool,
    },
    /// The open tickets: which alert has which ticket in which service desk.
    ///
    /// Read from the notifier's state, as the last delivery or `sync tickets`
    /// left it; no service desk is asked.
    Tickets {
        /// Only the tickets of this channel; empty = every one.
        #[arg(long = "channel", value_name = "NOTIFY_CHANNEL")]
        channel: Option<String>,
        /// The form of the answer: text or json.
        #[arg(long = "output", value_name = "OUTPUT", default_value = "text", action = clap::ArgAction::Set, value_parser = crate::output_json())]
        json: bool,
    },
}

#[derive(Subcommand)]
enum SyncCmd {
    /// Read the tickets of the open alerts back from the service desks.
    ///
    /// For every ticket a service-desk channel (icsf, servicenow, jira-sm, jira,
    /// bmc) holds open: its number and state are read and kept. Once someone
    /// works on it there, or it is done there, the AO problems it stands for
    /// are acknowledged — once — with the number and the state as the
    /// comment (`aoex moni acknowledge problem`; AO_MONI_BIN names another
    /// binary). Run it on a schedule (every minute). Only reads from the
    /// service desk. Exit 1 when a ticket could not be read or a problem not
    /// acknowledged. Needs the add-on ntfr.enterprise (edition Standard).
    Tickets {
        /// The service-desk channel to sync; empty = every one.
        #[arg(long = "channel", value_name = "NOTIFY_CHANNEL")]
        channel: Option<String>,
        /// true = a DRY RUN: the service desk is read and what would be
        /// acknowledged is shown — nothing acknowledged, nothing kept.
        #[arg(long = "dry-run", value_name = "DRY_RUN", num_args = 0..=1, default_missing_value = "true",
              action = clap::ArgAction::Set, default_value_t = false)]
        dry_run: bool,
        /// The form of the answer: text or json.
        #[arg(long = "output", value_name = "OUTPUT", default_value = "text", action = clap::ArgAction::Set, value_parser = crate::output_json())]
        json: bool,
    },
    /// Read back what people did with the alerts in PagerDuty, Opsgenie, Splunk On-Call and Alertmanager.
    ///
    /// For every alert a PagerDuty, Opsgenie, Splunk On-Call or Alertmanager
    /// channel holds open: its state there is read (PagerDuty: the incident's
    /// status, with the channel's `api_token`; Opsgenie: the alert's
    /// acknowledged and status; Splunk On-Call: the incident's phase, with the
    /// channel's `api_id` and `api_token`; Alertmanager: a silence over the alert counts as its
    /// acknowledgement) and kept on the alert. Once acknowledged there, the
    /// notices of its dedup key stop escalating and the AO problems it stands
    /// for are acknowledged — once — with the tool and the person as the
    /// comment (`aoex moni acknowledge problem`; AO_MONI_BIN names another
    /// binary). Resolved there, the problems get — once — a note that says so
    /// (`aoex moni add note`); moni's own check ends them. Run it on a
    /// schedule (every minute). Only reads from the far end. Exit 1 when an alert could not be read or a problem not acknowledged.
    Acknowledgements {
        /// The channel to read back; empty = every PagerDuty, Opsgenie, Splunk On-Call and Alertmanager channel.
        #[arg(long = "channel", value_name = "NOTIFY_CHANNEL")]
        channel: Option<String>,
        /// true = a DRY RUN: the far end is read and what would be
        /// acknowledged is shown — nothing acknowledged, nothing kept.
        #[arg(long = "dry-run", value_name = "DRY_RUN", num_args = 0..=1, default_missing_value = "true",
              action = clap::ArgAction::Set, default_value_t = false)]
        dry_run: bool,
        /// The form of the answer: text or json.
        #[arg(long = "output", value_name = "OUTPUT", default_value = "text", action = clap::ArgAction::Set, value_parser = crate::output_json())]
        json: bool,
    },
}

#[derive(Subcommand)]
// a parsed command line, built once: the size of its largest variant costs nothing
#[allow(clippy::large_enum_variant)]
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
        /// The body; empty = no body.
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
        /// A named fact that also IDENTIFIES the alert, KEY=VALUE: a field,
        /// and an Alertmanager label of its own (`job`, `source`, `target`,
        /// `phase` — what the trigger and its resolution carry alike, never a
        /// measured value). Repeatable.
        #[arg(long = "label", value_name = "NOTIFY_LABEL")]
        labels: Vec<String>,
        /// Where to look (a GUI link); empty = no link.
        #[arg(long, value_name = "NOTIFY_LINK")]
        link: Option<String>,
        /// trigger | resolve. A resolve closes what the trigger of the same
        /// dedup key opened (PagerDuty, Opsgenie, Alertmanager, a service desk);
        /// default: resolve for a kind ending in .resolved, .released,
        /// .recovered or .cleared, else trigger.
        #[arg(long, value_name = "NOTIFY_ACTION")]
        action: Option<String>,
        /// The dedup key (default `<source>.<stem>:<subject>`, e.g.
        /// `wfen.run:r7`).
        #[arg(long = "dedup-key", value_name = "DEDUP_KEY")]
        dedup_key: Option<String>,
        /// The caller's id of this MESSAGE: sent again under the same id it
        /// goes only where it has not arrived yet, past the window and the
        /// throttle it has passed already — a caller may try again until exit
        /// 0 without sending anything twice. Empty = every call sends.
        #[arg(long = "message-id", value_name = "NOTIFY_MESSAGE_ID")]
        message_id: Option<String>,
        /// When the event happened (RFC 3339), for a message sent later; a
        /// route's window is then judged by it (with --message-id). Empty = now.
        #[arg(long = "at", value_name = "NOTIFY_AT")]
        at: Option<String>,
        /// Send to this channel, past the routes. Repeatable.
        #[arg(long = "channel", value_name = "NOTIFY_CHANNEL")]
        channels: Vec<String>,
        /// Also POST the event to this URL (an ad-hoc webhook — an alert
        /// rule's own target). Repeatable.
        #[arg(long = "webhook-url", value_name = "WEBHOOK_URL")]
        webhook_urls: Vec<String>,
        /// Also mail it to this address, through the mail server of an smtp
        /// channel (`--mail-via`, else the first one; no smtp channel = the
        /// local mail relay, 127.0.0.1:2525). Repeatable.
        #[arg(long = "mail-to", value_name = "MAIL_TO")]
        mail_to: Vec<String>,
        /// The smtp channel whose server `--mail-to` and `--letter-file` use.
        #[arg(long = "mail-via", value_name = "MAIL_VIA")]
        mail_via: Option<String>,
        /// Send ONE LETTER to a person outside the estate and nothing else:
        /// a JSON file `{to, subject, text}`, or `-` for standard input — so
        /// neither the address nor the text (which may hold a link that is
        /// for its reader alone) stands on a command line. The letter is
        /// that subject and that text alone, from the sender of the smtp
        /// channel (`--mail-via`, else the first one; without one nothing is
        /// sent). The routes are not asked; the answer and an error hold
        /// neither the address nor the text.
        #[arg(long = "letter-file", value_name = "LETTER_FILE", conflicts_with_all = ["channels", "webhook_urls", "mail_to", "text", "fields", "labels", "link", "message_id"])]
        letter_file: Option<PathBuf>,
        /// The form of the answer: text or json.
        #[arg(long = "output", value_name = "OUTPUT", default_value = "text", action = clap::ArgAction::Set, value_parser = crate::output_json())]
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
        #[arg(long, value_name = "FAMILY")]
        family: Option<String>,
        /// The event to test (`run.failed`, or a full `wfen.run.failed`);
        /// needs --family. Empty = run.failed.
        #[arg(long, value_name = "NOTIFY_EVENT", requires = "family")]
        event: Option<String>,
        /// info | warning | error | critical (default error).
        #[arg(long, value_name = "NOTIFY_SEVERITY", default_value = "error")]
        severity: String,
        /// A named fact for the route globs, KEY=VALUE. Repeatable.
        #[arg(long = "field", value_name = "NOTIFY_FIELD")]
        fields: Vec<String>,
        /// The form of the answer: text or json.
        #[arg(long = "output", value_name = "OUTPUT", default_value = "text", action = clap::ArgAction::Set, value_parser = crate::output_json())]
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
        #[arg(long, value_name = "FAMILY", default_value = "ao")]
        family: String,
        /// The product layer between ao and the family (an event's
        /// `family` field: wfen running a prot card); empty = no product
        /// layer.
        #[arg(long, value_name = "NOTIFY_PRODUCT")]
        product: Option<String>,
        /// Read the family's routes from this file instead (a candidate
        /// to check before it is written); empty = the family's own file.
        #[arg(long = "routes-file", value_name = "ROUTES_FILE")]
        routes_file: Option<PathBuf>,
        /// Show which routes take this event (`run.failed` or
        /// `wfen.run.failed`) now; empty = no event, the routes alone.
        #[arg(long, value_name = "NOTIFY_EVENT")]
        event: Option<String>,
        /// The severity of the --event (default error).
        #[arg(long, value_name = "NOTIFY_SEVERITY", default_value = "error")]
        severity: String,
        /// A named fact of the --event, KEY=VALUE. Repeatable.
        #[arg(long = "field", value_name = "NOTIFY_FIELD")]
        fields: Vec<String>,
        /// The form of the answer: text or json.
        #[arg(long = "output", value_name = "OUTPUT", default_value = "text", action = clap::ArgAction::Set, value_parser = crate::output_json())]
        json: bool,
    },
    /// The standard events a route names without a family, and the kinds
    /// the families raise for each.
    Events {
        /// The form of the answer: text or json.
        #[arg(long = "output", value_name = "OUTPUT", default_value = "text", action = clap::ArgAction::Set, value_parser = crate::output_json())]
        json: bool,
    },
    /// List the configured channels, calendars and default routes.
    ///
    /// The configured channels (kind, where they deliver — never a secret),
    /// the calendars and the default routes, and what is wrong with the
    /// file.
    Channels {
        /// The form of the answer: text or json.
        #[arg(long = "output", value_name = "OUTPUT", default_value = "text", action = clap::ArgAction::Set, value_parser = crate::output_json())]
        json: bool,
    },
}

/// The command, with the service desks an add-on brings ([`ntfr_lib::desk`]);
/// the open binary has none.
/// `--output text|json` read as "json wanted" (the former `--json` is its alias, specs/run/cli/former.yaml).
pub(crate) fn output_json() -> impl clap::builder::TypedValueParser<Value = bool> {
    clap::builder::TypedValueParser::map(clap::builder::PossibleValuesParser::new(["text", "json"]), |s: String| s == "json")
}

pub fn main_with(desks: &'static [ntfr_lib::desk::Kind]) -> ExitCode {
    ntfr_lib::desk::register(desks);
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
        Top::Show { cmd: ShowCmd::Config { json } } => config_show(&path, json),
        Top::List { cmd: ListCmd::Tickets { channel, json } } => list_tickets(&path, channel.as_deref(), json),
        Top::Sync { cmd: SyncCmd::Tickets { channel, dry_run, json } } => sync_tickets(&path, channel.as_deref(), dry_run, json),
        Top::Sync { cmd: SyncCmd::Acknowledgements { channel, dry_run, json } } => sync_acks(&path, channel.as_deref(), dry_run, json),
        Top::List { cmd: ListCmd::Deliveries { channel, failed, since, limit, json } } => list_deliveries(channel.as_deref(), failed, &since, limit, json),
        Top::List { cmd: ListCmd::FailingChannels { json } } => failing_channels(json),
        Top::List { cmd: ListCmd::Notices { all, json } } => list_notices(all, json),
        Top::List { cmd: ListCmd::Silences { all, json } } => hush::list(all, json),
        Top::Deliver { cmd } => hush::deliver(&path, cmd),
        Top::List { cmd: ListCmd::ContactRules { person, json } } => contact_cmd::list(&path, person.as_deref(), json),
        Top::Receive { cmd: ReceiveCmd::Alerts { intake, file, dry_run, json } } => inbound::receive(&path, &intake, &file, dry_run, json),
        Top::Serve { listen, max_requests, port_file } => inbound::serve(&path, &listen, max_requests, port_file),
        Top::Acknowledge { cmd: AckCmd::Link { token, by, comment, dry_run, json } } => inbound::ack_link(&path, &token, by.as_deref(), &comment, dry_run, json),
        Top::Show { cmd: ShowCmd::OnCall { rota, at, json } } => on_call(&path, rota.as_deref(), at.as_deref(), json),
        Top::Add { cmd } => duty::add(&path, cmd, caller),
        Top::Remove { cmd } => duty::remove(cmd),
        Top::List { cmd: ListCmd::Overrides { rota, json } } => duty::list(&path, rota.as_deref(), json),
        Top::Acknowledge { cmd: AckCmd::Notice { dedup_key, by, comment, json } } => ack_notice(&dedup_key, by.as_deref(), &comment, json),
        Top::Escalate { cmd: EscalateCmd::Notices { dry_run, json } } => escalate(&path, dry_run, json),
        Top::GenMan { out } => gen_man(&out).map(|_| ExitCode::SUCCESS),
        Top::GenSpecsCli { out } => gen_specs_cli(&out).map(|_| ExitCode::SUCCESS),
        Top::Notify(NotifyCmd::Channels { json }) => channels(&path, json),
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
        Top::Notify(NotifyCmd::Send { event, title, text, severity, fields, labels, link, action, dedup_key, message_id, at, channels, webhook_urls, mail_to, mail_via, letter_file, json, dry_run }) => {
            if let Some(f) = &letter_file {
                return letter(&path, &event, f, mail_via.as_deref(), json, dry_run);
            }
            let (source, kind) = event.split_once('.').filter(|(s, k)| !s.is_empty() && !k.is_empty()).ok_or_else(|| format!("--event {event}: <source>.<kind>, e.g. wfen.run.failed"))?;
            let mut ev = Event::new(source, kind, Severity::parse(&severity)?, &title).text(&text);
            ev = fields_into(ev, &fields)?;
            for l in &labels {
                let (k, v) = l.split_once('=').filter(|(k, _)| !k.trim().is_empty()).ok_or_else(|| format!("--label {l}: KEY=VALUE"))?;
                ev = ev.label(k.trim(), v);
            }
            if let Some(l) = &link {
                ev = ev.link(l);
            }
            if let Some(a) = &action {
                ev = ev.action(Action::parse(a)?);
            }
            if let Some(k) = &dedup_key {
                ev = ev.dedup(k);
            }
            if let Some(t) = at.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
                let t = chrono::DateTime::parse_from_rfc3339(t).map_err(|e| format!("--at {t}: an RFC 3339 time, e.g. 2026-01-31T08:00:00Z ({e})"))?;
                ev.at = t.with_timezone(&chrono::Utc).to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
            }
            ev.id = message_id.map(|i| i.trim().to_string()).filter(|i| !i.is_empty());
            // a step that says it recognises itself: one message, at every start of the step
            if ev.id.is_none() {
                ev.id = fndn_prim::once::Work::here(&format!("ntfr send {event}")).map(|w| w.foreign_key());
            }
            let adhoc = !webhook_urls.is_empty() || !mail_to.is_empty();
            // THE DRY RUN: rendered, routed, nothing sent
            if dry_run {
                let cfg = Config::read(&path)?.unwrap_or_default();
                // the template each channel's route names (the message templates)
                let mut by: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new();
                let decisions = if channels.is_empty() && !adhoc {
                    let eff = Effective::load(&cfg, &ev.source, ev.fields.get("family").map(String::as_str))?;
                    let ds = eff.preview(&ev, chrono::Utc::now());
                    for er in eff.routes().iter().filter(|r| r.route.template.is_some()) {
                        for c in ds.iter().filter(|d| d.route == er.label()).flat_map(|d| d.channels.iter()) {
                            by.entry(c.clone()).or_insert_with(|| er.route.template.clone().unwrap_or_default());
                        }
                    }
                    ds
                } else {
                    Vec::new()
                };
                let mut to: Vec<String> = decisions.iter().flat_map(|d| d.channels.clone()).collect();
                to.extend(channels.iter().cloned());
                to.dedup();
                let unknown: Vec<&String> = channels.iter().filter(|c| !cfg.channel.contains_key(*c)).collect();
                // what a destination with a payload of its own would be sent (never a secret)
                let payloads: serde_json::Map<String, Value> = to
                    .iter()
                    .filter_map(|n| match cfg.channel.get(n) {
                        Some(ntfr_lib::Channel::Desk(d)) => Some((n.clone(), d.to.as_ref()?.preview(&ev))),
                        _ => None,
                    })
                    .collect();
                // what each channel would get: the title and text after its template
                let rendered: serde_json::Map<String, Value> = to
                    .iter()
                    .filter_map(|n| {
                        let (name, _) = ntfr_lib::template::chosen(&cfg, n, by.get(n).map(String::as_str))?;
                        let (e, why) = ntfr_lib::template::apply(&cfg, &ev, n, by.get(n).map(String::as_str));
                        Some((n.clone(), json!({ "template": name, "title": e.title, "text": e.text, "problem": why })))
                    })
                    .collect();
                let doc = json!({
                    "dry_run": true,
                    "rendered": rendered,
                    "event": ev.name(), "title": ev.title, "text": ev.text, "severity": severity,
                    "action": ev.action.word(), "dedup_key": ev.dedup_key(), "fields": ev.fields, "labels": ev.labels,
                    "decisions": decisions_json(&decisions),
                    "channels": to, "unknown_channels": unknown, "webhook_urls": webhook_urls, "mail_to": mail_to,
                    "payloads": payloads,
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
                    for (n, p) in &payloads {
                        println!("  {n}: {} {}", p["method"].as_str().unwrap_or(""), p["url"].as_str().unwrap_or(""));
                        println!("    {}", p["body"]);
                    }
                    for (n, r) in &rendered {
                        println!("  {n} (template {}): {}", r["template"].as_str().unwrap_or(""), r["title"].as_str().unwrap_or(""));
                        for l in r["text"].as_str().unwrap_or("").lines() {
                            println!("    {l}");
                        }
                    }
                    for u in &unknown {
                        println!("  PROBLEM: no channel `{u}` in {}", path.display());
                    }
                    println!("  nothing sent");
                }
                return Ok(if unknown.is_empty() { ExitCode::SUCCESS } else { ExitCode::from(1) });
            }
            // THE EVENT LOG: what happened, routed to somebody or not
            let kept = std::env::var("AO_NOTIFY_EVENT_FAMILIES").ok().filter(|f| !f.trim().is_empty()).unwrap_or_else(|| ntfr_lib::log::EVENT_FAMILIES.into());
            if ntfr_lib::log::keeps_events(&kept, &ev.source) {
                if let Err(e) = ntfr_lib::log::append_event(&ntfr_lib::log::events_dir_of(&ntfr_lib::state::path()), &ev, chrono::Utc::now()) {
                    eprintln!("event log: {e}");
                }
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
                cfg.address_of = Some(people::address_of);
                let eff = Effective::load(&cfg, &ev.source, ev.fields.get("family").map(String::as_str))?;
                let d = eff.dispatch(&ev);
                if d.already {
                    if json {
                        println!("{}", json!({ "event": ev.name(), "delivered": [], "routed": true, "already": true, "decisions": [], "problems": d.problems, "ok": true }));
                    } else {
                        println!("{}: this message was sent before, nothing sent", ev.name());
                    }
                    return Ok(ExitCode::SUCCESS);
                }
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
                    // no smtp channel: the local mail relay, from noreply@ this node
                    None => cfg.channel.values().find(|c| matches!(c, ntfr_lib::Channel::Smtp(_))).cloned().unwrap_or_else(|| {
                        ntfr_lib::Channel::Smtp(ntfr_lib::Smtp::relay(format!("AO <noreply@{}>", ntfr_lib::node_name()), Vec::new()))
                    }),
                };
                let ntfr_lib::Channel::Smtp(mut m) = via else { return Err("--mail-via names a channel that is not smtp".into()) };
                m.to = mail_to.clone();
                cfg.channel.insert("mail-to".into(), ntfr_lib::Channel::Smtp(m));
                names.push("mail-to".into());
            }
            // named channels keep their state too (a ticket's id)
            let st_path = ntfr_lib::state::path();
            let stateful = names.iter().any(|n| cfg.channel.get(n).is_some_and(|c| c.stateful()));
            let ds = if stateful {
                let _turn = ntfr_lib::state::turn(&st_path, &ev.dedup_key());
                let (ds, _) = ntfr_lib::state::outside(&st_path, chrono::Utc::now().timestamp(), |st| cfg.deliver_with(&ev, &names, st));
                ds
            } else {
                cfg.deliver(&ev, &names)
            };
            Ok(report(&ds, json))
        }
    }
}

/// ONE LETTER (`send --letter-file`): what it says and whom it goes to are
/// in no answer, no log and no error.
fn letter(path: &Path, event: &str, file: &Path, via: Option<&str>, json: bool, dry_run: bool) -> Result<ExitCode, String> {
    use std::io::Read;
    if event.split_once('.').is_none_or(|(s, k)| s.is_empty() || k.is_empty()) {
        return Err(format!("--event {event}: <source>.<kind>, e.g. shpp.account.confirm"));
    }
    let mut text = String::new();
    if file == Path::new("-") { std::io::stdin().read_to_string(&mut text) } else { std::fs::File::open(file).and_then(|mut f| f.read_to_string(&mut text)) }.map_err(|e| format!("--letter-file {}: {e}", file.display()))?;
    let l = ntfr_lib::Letter::read(&text).map_err(|e| format!("--letter-file {}: {e}", file.display()))?;
    let cfg = load(path)?;
    let (name, channel) = match via {
        Some(v) => (v.to_string(), cfg.channel.get(v).ok_or_else(|| format!("--mail-via {v}: no such channel"))?),
        None => cfg.channel.iter().find(|(_, c)| matches!(c, ntfr_lib::Channel::Smtp(_))).map(|(n, c)| (n.clone(), c)).ok_or_else(|| format!("{}: no smtp channel — a letter needs one", path.display()))?,
    };
    let ntfr_lib::Channel::Smtp(m) = channel else { return Err("--mail-via names a channel that is not smtp".into()) };
    if dry_run {
        if json {
            println!("{}", json!({ "dry_run": true, "event": event, "channels": [name], "letter": true, "sent": false }));
        } else {
            println!("DRY RUN — {event}: one letter through {name}\n  nothing sent");
        }
        return Ok(ExitCode::SUCCESS);
    }
    let (ok, detail) = match ntfr_lib::send_letter(m, &l) {
        Ok(d) => (true, d),
        Err(d) => (false, d),
    };
    Ok(report(&[Delivery { channel: name, kind: "smtp".into(), ok, detail }], json))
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

/// The open tickets of the service-desk channels (one channel, or all), oldest first.
fn ticket_rows(cfg: &Config, st: &ntfr_lib::State, channel: Option<&str>) -> Vec<Value> {
    let mut rows: Vec<(i64, Value)> = st
        .open
        .iter()
        .filter_map(|(k, o)| {
            let (c, key) = k.split_once('|')?;
            let Some(ntfr_lib::Channel::Desk(d)) = cfg.channel.get(c) else { return None };
            if channel.is_some_and(|x| x != c) {
                return None;
            }
            let since = chrono::DateTime::from_timestamp(o.at, 0).map(|t| t.to_rfc3339_opts(chrono::SecondsFormat::Secs, true));
            let row = json!({ "channel": c, "kind": d.kind, "ticket": o.number.as_ref().or(o.id.as_ref()), "state": o.remote_state, "alert": key, "members": o.members, "since": since, "acked": o.synced.is_some() });
            Some((o.at, row))
        })
        .collect();
    rows.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1["channel"].as_str().cmp(&b.1["channel"].as_str())));
    rows.into_iter().map(|r| r.1).collect()
}

/// `list tickets`: the open tickets the state holds; nothing asked of a service desk.
fn list_tickets(path: &Path, channel: Option<&str>, json: bool) -> Result<ExitCode, String> {
    let cfg = Config::read(path)?.unwrap_or_default();
    let st = ntfr_lib::State::read(&ntfr_lib::state::path());
    let rows = ticket_rows(&cfg, &st, channel);
    if json {
        println!("{}", json!({ "tickets": rows }));
    } else if rows.is_empty() {
        println!("no open tickets");
    } else {
        let s = |r: &Value, k: &str| r[k].as_str().unwrap_or("—").to_string();
        for r in &rows {
            println!("{:<12} {:<14} {:<14} {:<20} {}", s(r, "channel"), s(r, "ticket"), s(r, "state"), s(r, "since"), s(r, "alert"));
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// `sync tickets`: every open ticket read back.
fn sync_tickets(path: &Path, channel: Option<&str>, dry_run: bool, json: bool) -> Result<ExitCode, String> {
    let cfg = load(path)?;
    if let Some(c) = channel {
        match cfg.channel.get(c) {
            Some(ntfr_lib::Channel::Desk(_)) => {}
            Some(other) => return Err(format!("--channel {c}: a {} channel, no service desk ({})", other.kind(), ntfr_lib::desk::KINDS.join(", "))),
            None => return Err(format!("--channel {c}: no channel `{c}` in {}", path.display())),
        }
    }
    if !ntfr_lib::desk::registered() {
        return Err(ntfr_lib::desk::not_in_edition("sync tickets"));
    }
    let st_path = ntfr_lib::state::path();
    let all = |st: &mut ntfr_lib::State| -> Vec<_> {
        let desks = cfg.channel.iter().filter(|(n, _)| channel.is_none_or(|c| c == *n));
        desks.filter_map(|(n, c)| match c { ntfr_lib::Channel::Desk(d) => d.to.as_ref().map(|t| t.sync(n, st, dry_run, &ntfr_lib::desk::moni_acknowledge)), _ => None }).flatten().collect()
    };
    let rows = if dry_run { all(&mut ntfr_lib::State::read(&st_path)) } else { ntfr_lib::state::outside(&st_path, chrono::Utc::now().timestamp(), all).0 };
    let failed = rows.iter().any(|r| r.action == "error");
    if json {
        println!("{}", json!({ "dry_run": dry_run, "tickets": rows, "ok": !failed }));
    } else if rows.is_empty() {
        println!("no open tickets{}", if dry_run { " (dry run)" } else { "" });
    } else {
        if dry_run {
            println!("DRY RUN — nothing acknowledged, nothing kept");
        }
        for r in &rows {
            println!("{:<10} {:<36} {:<14} {:<28} {:<18} {}", r.channel, r.key, r.number.as_deref().unwrap_or("—"), r.state.as_deref().unwrap_or("—"), r.action, r.detail);
        }
    }
    Ok(if failed { ExitCode::from(1) } else { ExitCode::SUCCESS })
}

fn ts(t: i64) -> String {
    chrono::DateTime::from_timestamp(t, 0).map(|t| t.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)).unwrap_or_default()
}

/// The calling account (`--by` absent).
fn caller() -> String {
    std::env::var("USER").or_else(|_| std::env::var("LOGNAME")).unwrap_or_else(|_| "?".into())
}

/// `list deliveries`: the log, newest last.
fn list_deliveries(channel: Option<&str>, failed: bool, since: &str, limit: usize, json: bool) -> Result<ExitCode, String> {
    let back = ntfr_lib::routes::duration_secs(since).map_err(|e| e.replace("throttle", "--since"))?;
    let dir = ntfr_lib::log::dir_of(&ntfr_lib::state::path());
    let mut recs: Vec<_> = ntfr_lib::log::read(&dir, chrono::Utc::now().timestamp() - back)?.into_iter().filter(|r| channel.is_none_or(|c| c == r.channel) && (!failed || !r.ok)).collect();
    let skip = recs.len().saturating_sub(limit);
    recs.drain(..skip);
    if json {
        println!("{}", json!({ "log": dir, "deliveries": recs }));
    } else if recs.is_empty() {
        println!("no deliveries since {since} ({})", dir.display());
    } else {
        for r in &recs {
            let how = match (&r.fallback_for, &r.escalation) {
                (Some(f), _) => format!(" (fallback for {f})"),
                (_, Some(p)) => format!(" (escalation {p} level {}{})", r.level.unwrap_or(0), r.person.as_deref().map(|p| format!(", {p}")).unwrap_or_default()),
                _ => String::new(),
            };
            println!("{} {:<24} {:<16} {:<14} {}  {}{how}", r.at, r.event, r.route.as_deref().unwrap_or("—"), r.channel, if r.ok { "ok    " } else { "FAILED" }, r.detail);
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// `list failing-channels`.
fn failing_channels(json: bool) -> Result<ExitCode, String> {
    let st = ntfr_lib::State::read(&ntfr_lib::state::path());
    let after = ntfr_lib::state::failing_after();
    let rows: Vec<Value> = st.failing.iter().map(|(c, f)| json!({ "channel": c, "since": ts(f.since), "failures": f.count, "last": ts(f.last), "detail": f.detail, "keeps_failing": f.count >= after })).collect();
    if json {
        println!("{}", json!({ "failing_after": after, "channels": rows }));
    } else if rows.is_empty() {
        println!("no channel is failing");
    } else {
        for r in &rows {
            println!("{:<16} {} failure(s) in a row since {}{}  {}", r["channel"].as_str().unwrap_or(""), r["failures"], r["since"].as_str().unwrap_or(""), if r["keeps_failing"] == true { " — KEEPS FAILING" } else { "" }, r["detail"].as_str().unwrap_or(""));
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn notice_json(n: &ntfr_lib::rota::Notice) -> Value {
    let told: Vec<Value> = n.told.iter().map(|(l, t)| json!({ "level": l, "at": ts(t.at), "person": t.person, "channels": t.channels })).collect();
    json!({
        "policy": n.policy, "dedup_key": n.dedup_key, "route": n.route, "event": n.event["event"], "title": n.event["title"],
        "opened": ts(n.opened), "level": n.level(), "told": told,
        "acknowledged": n.acked.as_ref().map(|a| json!({ "by": a.by, "at": ts(a.at), "via": a.via, "comment": a.comment })),
        "resolved": n.resolved.map(ts),
    })
}

/// `list notices`.
fn list_notices(all: bool, json: bool) -> Result<ExitCode, String> {
    let st = ntfr_lib::State::read(&ntfr_lib::state::path());
    let rows: Vec<Value> = st.notices.values().filter(|n| all || n.open()).map(notice_json).collect();
    if json {
        println!("{}", json!({ "notices": rows }));
    } else if rows.is_empty() {
        println!("no {}notices", if all { "" } else { "open " });
    } else {
        for r in &rows {
            let ack = r["acknowledged"].as_object().map(|a| format!("acknowledged by {} via {}", a["by"].as_str().unwrap_or(""), a["via"].as_str().unwrap_or(""))).unwrap_or_else(|| "NOT ACKNOWLEDGED".into());
            let state = if r["resolved"].is_null() { ack } else { format!("resolved {}", r["resolved"].as_str().unwrap_or("")) };
            println!("{:<8} level {} {:<32} {:<20} {state}  {}", r["policy"].as_str().unwrap_or(""), r["level"], r["dedup_key"].as_str().unwrap_or(""), r["opened"].as_str().unwrap_or(""), r["title"].as_str().unwrap_or(""));
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// `acknowledge notice`.
fn ack_notice(key: &str, by: Option<&str>, comment: &str, json: bool) -> Result<ExitCode, String> {
    let by = by.map(str::to_string).unwrap_or_else(caller);
    let now = chrono::Utc::now().timestamp();
    let (keys, p) = ntfr_lib::state::with(&ntfr_lib::state::path(), now, |st| st.acknowledge(key, &by, "cli", comment, now));
    if let Some(p) = p {
        return Err(p);
    }
    if json {
        println!("{}", json!({ "dedup_key": key, "by": by, "acknowledged": keys }));
    } else if keys.is_empty() {
        println!("no open, unacknowledged notice has the dedup key {key}");
    } else {
        println!("acknowledged by {by}: {}", keys.join(", "));
    }
    Ok(if keys.is_empty() { ExitCode::from(1) } else { ExitCode::SUCCESS })
}

/// `show on-call`.
fn on_call(path: &Path, rota: Option<&str>, at: Option<&str>, json: bool) -> Result<ExitCode, String> {
    let cfg = load(path)?;
    let at = match at {
        Some(a) => chrono::DateTime::parse_from_rfc3339(a).map_err(|e| format!("--at {a}: {e} (RFC 3339)"))?.with_timezone(&chrono::Utc),
        None => chrono::Utc::now(),
    };
    if let Some(r) = rota.filter(|r| !cfg.rota.contains_key(*r)) {
        return Err(format!("--rota {r}: no rota `{r}` in {}", path.display()));
    }
    let mut rows = Vec::new();
    for (name, r) in cfg.rota.iter().filter(|(n, _)| rota.is_none_or(|x| x == *n)) {
        let row = match r.on_duty(at) {
            Ok((who, why)) => json!({ "rota": name, "on_duty": who, "why": why, "channels": cfg.person.get(&who).map(|p| p.channels.clone()).unwrap_or_default(), "turn": r.turn.word(), "timezone": r.timezone }),
            Err(e) => json!({ "rota": name, "error": e }),
        };
        rows.push(row);
    }
    if json {
        println!("{}", json!({ "at": at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true), "rotas": rows }));
    } else if rows.is_empty() {
        println!("no rotas in {}", path.display());
    } else {
        for r in &rows {
            match r["error"].as_str() {
                Some(e) => println!("{:<12} ERROR {e}", r["rota"].as_str().unwrap_or("")),
                None => println!("{:<12} {:<12} {:<34} {}", r["rota"].as_str().unwrap_or(""), r["on_duty"].as_str().unwrap_or(""), r["why"].as_str().unwrap_or(""), r["channels"].as_array().map(|c| c.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ")).unwrap_or_default()),
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// `escalate notices`.
fn escalate(path: &Path, dry_run: bool, json: bool) -> Result<ExitCode, String> {
    let cfg = load(path)?;
    let rows = ntfr_lib::rota::escalate(&cfg, &ntfr_lib::state::path(), chrono::Utc::now(), dry_run);
    let failed = rows.iter().any(|r| r.action == "error" || r.detail.contains("FAILED"));
    if json {
        println!("{}", json!({ "dry_run": dry_run, "escalated": rows, "ok": !failed }));
    } else if rows.is_empty() {
        println!("no notice is due{}", if dry_run { " (dry run)" } else { "" });
    } else {
        for r in &rows {
            println!("{:<8} {:<32} level {} {:<10} {:<16} {}  {}", r.policy, r.dedup_key, r.level, r.person.as_deref().unwrap_or("—"), r.action, r.channels.join(", "), r.detail);
        }
    }
    Ok(if failed { ExitCode::from(1) } else { ExitCode::SUCCESS })
}

/// `sync acknowledgements`.
fn sync_acks(path: &Path, channel: Option<&str>, dry_run: bool, json: bool) -> Result<ExitCode, String> {
    let cfg = load(path)?;
    if let Some(c) = channel {
        match cfg.channel.get(c) {
            Some(ntfr_lib::Channel::Pagerduty(_) | ntfr_lib::Channel::Opsgenie(_) | ntfr_lib::Channel::SplunkOncall(_) | ntfr_lib::Channel::Alertmanager(_)) => {}
            Some(other) => return Err(format!("--channel {c}: a {} channel — read back are pagerduty, opsgenie, splunk-oncall and alertmanager", other.kind())),
            None => return Err(format!("--channel {c}: no channel `{c}` in {}", path.display())),
        }
    }
    let st_path = ntfr_lib::state::path();
    let now = chrono::Utc::now().timestamp();
    let (ack, note) = (&ntfr_lib::desk::moni_acknowledge, &ntfr_lib::splunkback::moni_note);
    let rows = if dry_run { ntfr_lib::ackback::sync(&cfg, &mut ntfr_lib::State::read(&st_path), channel, true, ack, note, now) } else { ntfr_lib::state::outside(&st_path, now, |st| ntfr_lib::ackback::sync(&cfg, st, channel, false, ack, note, now)).0 };
    let failed = rows.iter().any(|r| r.action == "error");
    if json {
        println!("{}", json!({ "dry_run": dry_run, "alerts": rows, "ok": !failed }));
    } else if rows.is_empty() {
        println!("no open alerts in PagerDuty, Opsgenie, Splunk On-Call or Alertmanager channels{}", if dry_run { " (dry run)" } else { "" });
    } else {
        if dry_run {
            println!("DRY RUN — nothing acknowledged, nothing kept");
        }
        for r in &rows {
            println!("{:<10} {:<36} {:<14} {:<12} {:<18} {}", r.channel, r.key, r.state.as_deref().unwrap_or("—"), r.by.as_deref().unwrap_or("—"), r.action, r.detail);
        }
    }
    Ok(if failed { ExitCode::from(1) } else { ExitCode::SUCCESS })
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
            println!("  {:<28} {:<20} {} → {}", r.label(), r.status.word(), sel.join(" · "), x.targets_text());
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
        "throttle": x.throttle, "throttle_key": x.throttle_key, "forced": x.forced, "channels": x.channels, "channel_kinds": x.channel_kinds, "to": x.to,
    })
}

const EXAMPLE: &str = r#"# $AO_HOME/config/ntfr/notify.toml — secrets by reference (env:NAME | file:PATH)
[channel.ops-mail]
kind = "smtp"                  # smtp | webhook | slack | teams | mattermost | matrix | pagerduty | opsgenie
host = "mail.example.com"      #   | alertmanager | twilio | sns | ntfy | gotify | google-chat | rocketchat | discord
                               #   | telegram | splunk-oncall | splunk-hec | syslog | snmp | broker | icsf | servicenow | jira-sm | jira | bmc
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

/// `aoex ntfr show config`: where the central file and the state are.
fn config_show(path: &Path, json: bool) -> Result<ExitCode, String> {
    let (v, text) = config_report(path, &default_config_path(), &ntfr_lib::state::path());
    if json {
        println!("{v}");
    } else {
        println!("{text}");
    }
    Ok(ExitCode::SUCCESS)
}

/// `show config`: the configuration in force (and whether it is there),
/// the default one, the throttle state — as JSON and as two lines.
fn config_report(path: &Path, default: &Path, state: &Path) -> (serde_json::Value, String) {
    let v = json!({ "config": path.display().to_string(), "config_exists": path.is_file(), "default": default.display().to_string(),
        "state": state.display().to_string() });
    let text = format!("in force  {}{}\nstate     {}", path.display(), if path.is_file() { "" } else { " (none)" }, state.display());
    (v, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    // tests: show config
    #[test]
    fn show_config_names_the_file_in_force_whether_it_is_there_and_the_state() {
        let d = tempfile::tempdir().unwrap();
        let cfg = d.path().join("notify.toml");
        let (v, text) = config_report(&cfg, Path::new("/appl/ao/config/ntfr/notify.toml"), &d.path().join("state.json"));
        assert_eq!(v["config_exists"], false);
        assert!(text.starts_with(&format!("in force  {} (none)", cfg.display())), "{text}");
        std::fs::write(&cfg, "").unwrap();
        let (v, text) = config_report(&cfg, Path::new("/appl/ao/config/ntfr/notify.toml"), &d.path().join("state.json"));
        assert_eq!((v["config_exists"].as_bool(), v["default"].as_str()), (Some(true), Some("/appl/ao/config/ntfr/notify.toml")));
        assert!(!text.contains("(none)") && text.ends_with(&format!("state     {}", d.path().join("state.json").display())), "{text}");
    }
    // tests: list notices
    #[test]
    fn list_notices_says_the_level_who_was_told_and_who_acknowledged() {
        use ntfr_lib::rota::{Ack, Notice, Told};
        let mut n = Notice { policy: "ops".into(), dedup_key: "moni.problem:disk/h1".into(), event: json!({ "event": "moni.problem.opened", "title": "disk full" }), opened: 0, ..Default::default() };
        n.told.insert(0, Told { at: 60, person: Some("alice".into()), channels: vec!["sms-alice".into()], ..Default::default() });
        n.told.insert(1, Told { at: 120, person: None, channels: vec!["lead".into()], ..Default::default() });
        let v = notice_json(&n);
        assert_eq!((v["policy"].as_str(), v["dedup_key"].as_str(), v["title"].as_str(), v["level"].as_u64()), (Some("ops"), Some("moni.problem:disk/h1"), Some("disk full"), Some(1)));
        assert_eq!((v["opened"].as_str(), v["told"][0]["person"].as_str(), v["told"][1]["channels"][0].as_str()), (Some("1970-01-01T00:00:00Z"), Some("alice"), Some("lead")));
        assert!(v["acknowledged"].is_null() && v["resolved"].is_null());
        n.acked = Some(Ack { by: "bob".into(), at: 180, via: "cli".into(), comment: "seen".into() });
        n.resolved = Some(240);
        let v = notice_json(&n);
        assert_eq!((v["acknowledged"]["by"].as_str(), v["acknowledged"]["via"].as_str(), v["resolved"].as_str()), (Some("bob"), Some("cli"), Some("1970-01-01T00:04:00Z")));
    }
    // tests: list tickets
    #[test]
    fn list_tickets_names_the_open_tickets_of_the_service_desks_only() {
        let cfg = Config::parse_unchecked("[channel.jira]\nkind = \"jira-sm\"\nurl = \"http://127.0.0.1:1\"\nproject = \"ITSM\"\ntoken = \"env:X\"\n[channel.hook]\nkind = \"webhook\"\nurl = \"http://127.0.0.1:1\"\n").unwrap();
        let mut st = ntfr_lib::State::default();
        let open = |at, n: &str, synced: Option<&str>| ntfr_lib::state::Open { at, number: Some(n.into()), members: vec!["disk/h1".into()], synced: synced.map(str::to_string), ..Default::default() };
        st.set_open("jira", "b", open(20, "ITSM-2", Some("acknowledged")));
        st.set_open("jira", "a", open(10, "ITSM-1", None));
        st.set_open("hook", "c", open(5, "x", None));
        st.set_open("gone", "d", open(5, "y", None));
        let rows = ticket_rows(&cfg, &st, None);
        let got: Vec<_> = rows.iter().map(|r| (r["ticket"].as_str().unwrap(), r["kind"].as_str().unwrap(), r["acked"].as_bool().unwrap())).collect();
        assert_eq!(got, [("ITSM-1", "jira-sm", false), ("ITSM-2", "jira-sm", true)]);
        assert!(ticket_rows(&cfg, &st, Some("hook")).is_empty());
        assert_eq!(ticket_rows(&cfg, &st, Some("jira")).len(), 2);
    }
}

/// THE FORMER FORMS (specs/run/cli/former.yaml, the shared layer ao-clap
/// `command_spec::former`): each old call is rewritten to the new form the
/// parser takes, named in a warning (`--json` stays, silent); from the
/// table's release on it is refused.
#[cfg(test)]
mod former_forms {
    use clap::{CommandFactory, Parser};
    use command_spec::former::{rewrite, Table};

    fn table() -> Table {
        Table::from_yaml(include_str!("../../specs/run/cli/former.yaml")).expect("former.yaml")
    }

    fn judge(call: &[&str], release: &str) -> Result<(Vec<String>, Vec<String>), String> {
        let argv: Vec<String> = std::iter::once("aoex-ntfr").chain(call.iter().copied()).map(String::from).collect();
        let cmd = crate::Cli::command();
        let r = rewrite(&argv, "ntfr", Some(&table()), &command_spec::command_path::ClapShape(&cmd), Some(release))?;
        Ok((r.argv, r.warnings))
    }

    #[test]
    fn the_former_forms_run_with_a_warning_until_their_release() {
        let cases: &[(&[&str], &[&str], bool)] = &[
        (&["list", "notices", "--all", "--json"][..], &["list", "notices", "--all", "true", "--output", "json"][..], true),
        (&["list", "deliveries", "--failed"][..], &["list", "deliveries", "--failed", "true"][..], true),
        (&["channels", "--json"][..], &["channels", "--output", "json"][..], true),
        ];
        for (old, new, warned) in cases {
            let (argv, warnings) = judge(old, "1.1.68").unwrap();
            assert_eq!(&argv[1..], *new, "{old:?}");
            assert_eq!(!warnings.is_empty(), *warned, "{old:?}: {warnings:?}");
            assert!(warnings.iter().all(|w| w.contains("is an old form")), "{warnings:?}");
            crate::Cli::try_parse_from(&argv).unwrap_or_else(|e| panic!("{old:?} -> {argv:?}: {e}"));
            if *warned {
                let refused = judge(old, "1.1.71").unwrap_err();
                assert!(refused.contains("refused since v1.1.71"), "{old:?}: {refused}");
            }
        }
    }
}
