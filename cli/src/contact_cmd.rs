//! `add contact-rule`, `remove contact-rule`, `list contact-rules`, `add
//! quiet-hours`, `remove quiet-hours`: a person's own notification rules,
//! kept by command ([`ntfr_lib::contact`]).

use std::path::Path;
use std::process::ExitCode;

use ntfr_lib::contact::{self, Quiet, Rule};
use ntfr_lib::Severity;
use serde_json::json;

#[derive(clap::Args)]
pub struct AddRule {
    /// The person (a `[person.<name>]` of the configuration).
    #[arg(long, value_name = "PERSON")]
    pub person: String,
    /// A channel the rule tells. Repeatable.
    #[arg(long = "channel", value_name = "NOTIFY_CHANNEL", required = true)]
    pub channels: Vec<String>,
    /// From this severity on: info | warning | error | critical.
    #[arg(long = "min-severity", value_name = "NOTIFY_SEVERITY", default_value = "info")]
    pub min_severity: String,
    /// Told this long after the person's level, while nobody acknowledged (`5m`); empty = at once.
    #[arg(long, value_name = "AFTER")]
    pub after: Option<String>,
    /// Who keeps it; empty = the calling account.
    #[arg(long, value_name = "BY")]
    pub by: Option<String>,
    /// true = a DRY RUN: the rule checked and shown — nothing kept.
    #[arg(long = "dry-run", value_name = "DRY_RUN", num_args = 0..=1, default_missing_value = "true", action = clap::ArgAction::Set, default_value_t = false)]
    pub dry_run: bool,
    /// The form of the answer: text or json.
    #[arg(long = "output", value_name = "OUTPUT", default_value = "text", action = clap::ArgAction::Set, value_parser = crate::output_json())]
    pub json: bool,
}

#[derive(clap::Args)]
pub struct RemoveRule {
    /// The rule's id (`aoex ntfr list contact-rules`).
    #[arg(long, value_name = "CONTACT_RULE_ID")]
    pub id: String,
    /// true = a DRY RUN: the rule shown — nothing removed.
    #[arg(long = "dry-run", value_name = "DRY_RUN", num_args = 0..=1, default_missing_value = "true", action = clap::ArgAction::Set, default_value_t = false)]
    pub dry_run: bool,
    /// The form of the answer: text or json.
    #[arg(long = "output", value_name = "OUTPUT", default_value = "text", action = clap::ArgAction::Set, value_parser = crate::output_json())]
    pub json: bool,
}

#[derive(clap::Args)]
pub struct AddQuiet {
    /// The person (a `[person.<name>]` of the configuration).
    #[arg(long, value_name = "PERSON")]
    pub person: String,
    /// The start, local HH:MM.
    #[arg(long, value_name = "QUIET_FROM")]
    pub from: String,
    /// The end, local HH:MM (before the start: over midnight).
    #[arg(long, value_name = "QUIET_TO")]
    pub to: String,
    /// The time zone (IANA); empty = UTC.
    #[arg(long, value_name = "TIMEZONE")]
    pub timezone: Option<String>,
    /// What still comes through: info | warning | error | critical.
    #[arg(long = "min-severity", value_name = "NOTIFY_SEVERITY", default_value = "critical")]
    pub min_severity: String,
    /// true = a DRY RUN: the quiet hours checked and shown — nothing kept.
    #[arg(long = "dry-run", value_name = "DRY_RUN", num_args = 0..=1, default_missing_value = "true", action = clap::ArgAction::Set, default_value_t = false)]
    pub dry_run: bool,
    /// The form of the answer: text or json.
    #[arg(long = "output", value_name = "OUTPUT", default_value = "text", action = clap::ArgAction::Set, value_parser = crate::output_json())]
    pub json: bool,
}

#[derive(clap::Args)]
pub struct RemoveQuiet {
    /// The person whose kept quiet hours end (those of the file are removed there).
    #[arg(long, value_name = "PERSON")]
    pub person: String,
    /// true = a DRY RUN: shown — nothing removed.
    #[arg(long = "dry-run", value_name = "DRY_RUN", num_args = 0..=1, default_missing_value = "true", action = clap::ArgAction::Set, default_value_t = false)]
    pub dry_run: bool,
    /// The form of the answer: text or json.
    #[arg(long = "output", value_name = "OUTPUT", default_value = "text", action = clap::ArgAction::Set, value_parser = crate::output_json())]
    pub json: bool,
}

fn dry(d: bool) -> &'static str {
    if d {
        "DRY RUN — would keep "
    } else {
        ""
    }
}

pub fn add_rule(path: &Path, a: AddRule, caller: impl FnOnce() -> String) -> Result<ExitCode, String> {
    let cfg = crate::load(path)?;
    let by = a.by.clone().filter(|b| !b.trim().is_empty()).unwrap_or_else(caller);
    let r = Rule { id: String::new(), person: a.person.clone(), channels: a.channels.clone(), min_severity: Severity::parse(&a.min_severity)?, after: a.after.clone().filter(|x| !x.trim().is_empty()), by };
    let r = contact::change(&contact::path(), a.dry_run, |k| contact::add_rule(&cfg, k, r))?;
    if a.json {
        println!("{}", json!({ "dry_run": a.dry_run, "rule": r }));
    } else {
        println!("{}{}: {} gets {} from {} on{}", dry(a.dry_run), r.id, r.person, r.channels.join(", "), r.min_severity.word(), r.after.as_ref().map(|x| format!(", {x} later")).unwrap_or_else(|| ", at once".into()));
    }
    Ok(ExitCode::SUCCESS)
}

pub fn remove_rule(r: RemoveRule) -> Result<ExitCode, String> {
    let x = contact::change(&contact::path(), r.dry_run, |k| contact::remove_rule(k, &r.id))?;
    if r.json {
        println!("{}", json!({ "dry_run": r.dry_run, "removed": x }));
    } else {
        println!("{}removed {}: {} no longer gets {}", if r.dry_run { "DRY RUN — would have " } else { "" }, x.id, x.person, x.channels.join(", "));
    }
    Ok(ExitCode::SUCCESS)
}

pub fn add_quiet(path: &Path, a: AddQuiet) -> Result<ExitCode, String> {
    let cfg = crate::load(path)?;
    if !cfg.person.contains_key(&a.person) {
        return Err(format!("--person {}: no person `{0}` in the configuration", a.person));
    }
    let q = Quiet { from: a.from.clone(), to: a.to.clone(), timezone: a.timezone.clone().filter(|t| !t.trim().is_empty()), min_severity: Severity::parse(&a.min_severity)? };
    let wrong = q.problems();
    if !wrong.is_empty() {
        return Err(wrong.join("; "));
    }
    contact::change(&contact::path(), a.dry_run, |k| {
        k.quiet.insert(a.person.clone(), q.clone());
        Ok(())
    })?;
    if a.json {
        println!("{}", json!({ "dry_run": a.dry_run, "person": a.person, "quiet": q }));
    } else {
        println!("{}quiet hours of {}: {} to {} ({}), {} and above still come through", dry(a.dry_run), a.person, q.from, q.to, q.timezone.as_deref().unwrap_or("UTC"), q.min_severity.word());
    }
    Ok(ExitCode::SUCCESS)
}

pub fn remove_quiet(r: RemoveQuiet) -> Result<ExitCode, String> {
    let q = contact::change(&contact::path(), r.dry_run, |k| k.quiet.remove(&r.person).ok_or_else(|| format!("--person {}: no kept quiet hours", r.person)))?;
    if r.json {
        println!("{}", json!({ "dry_run": r.dry_run, "person": r.person, "removed": q }));
    } else {
        println!("{}removed the quiet hours of {} ({} to {})", if r.dry_run { "DRY RUN — would have " } else { "" }, r.person, q.from, q.to);
    }
    Ok(ExitCode::SUCCESS)
}

pub fn list(path: &Path, person: Option<&str>, json_out: bool) -> Result<ExitCode, String> {
    let cfg = crate::load(path)?;
    let mut rows = Vec::new();
    for (name, p) in cfg.person.iter().filter(|(n, _)| person.is_none_or(|x| x == *n)) {
        for (i, r) in p.rules.iter().enumerate() {
            rows.push(json!({ "person": name, "id": if r.id.is_empty() { format!("file#{}", i + 1) } else { r.id.clone() }, "channels": r.channels, "min_severity": r.min_severity.word(), "after": r.after, "kept": !r.id.is_empty() }));
        }
        if p.rules.is_empty() {
            rows.push(json!({ "person": name, "id": "—", "channels": p.channels, "min_severity": "info", "after": null, "kept": false }));
        }
        if let Some(q) = &p.quiet {
            rows.push(json!({ "person": name, "id": "quiet", "quiet": q }));
        }
    }
    if json_out {
        println!("{}", json!({ "contact_rules": rows }));
    } else if rows.is_empty() {
        println!("no people");
    } else {
        for r in &rows {
            if let Some(q) = r.get("quiet") {
                println!("{:<10} quiet    {} to {} {} — {} and above come through", r["person"].as_str().unwrap_or(""), q["from"].as_str().unwrap_or(""), q["to"].as_str().unwrap_or(""), q["timezone"].as_str().unwrap_or("UTC"), q["min_severity"].as_str().unwrap_or(""));
                continue;
            }
            let chans: Vec<&str> = r["channels"].as_array().into_iter().flatten().filter_map(|c| c.as_str()).collect();
            println!("{:<10} {:<8} {:<24} from {:<8} {}", r["person"].as_str().unwrap_or(""), r["id"].as_str().unwrap_or(""), chans.join(", "), r["min_severity"].as_str().unwrap_or(""), r["after"].as_str().map(|a| format!("{a} later")).unwrap_or_else(|| "at once".into()));
        }
    }
    Ok(ExitCode::SUCCESS)
}
