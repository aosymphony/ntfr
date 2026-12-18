//! TWO-WAY ACKNOWLEDGEMENT through the built command: `aoex ntfr sync
//! acknowledgements` reads the open alert back from PagerDuty's REST API (a
//! local server with its documented answer), acknowledges the open notice
//! and — once — the problem at moni (a stub that keeps its arguments).

use std::path::{Path, PathBuf};
use std::process::Command;

use ntfr_lib::rota::{notice_key, Notice};
use ntfr_lib::testkit::Mock;
use serde_json::Value;

const KEY: &str = "moni.problem:disk/h1";

struct Estate(tempfile::TempDir);

impl Estate {
    /// An estate with one PagerDuty channel, its alert open, and the notice of it.
    fn new(api: &str) -> Estate {
        use std::os::unix::fs::PermissionsExt;
        let e = Estate(tempfile::tempdir().unwrap());
        std::fs::write(e.at("notify.toml"), format!("[channel.pd]\nkind = \"pagerduty\"\nrouting_key = \"env:PD_KEY\"\napi_token = \"env:PD_TOKEN\"\napi_url = \"{api}\"\nretries = 0\n[channel.hook]\nkind = \"webhook\"\nurl = \"{api}\"\n")).unwrap();
        std::fs::write(e.at("moni"), format!("#!/bin/sh\necho \"$@\" >> '{}'\n", e.at("moni.calls").display())).unwrap();
        std::fs::set_permissions(e.at("moni"), std::fs::Permissions::from_mode(0o755)).unwrap();
        let (_, problem) = ntfr_lib::state::with(&e.at("state.json"), 0, |st| {
            st.set_open("pd", KEY, ntfr_lib::state::Open { members: vec!["disk/h1".into()], ..Default::default() });
            st.notices.insert(notice_key("ops", KEY), Notice { policy: "ops".into(), dedup_key: KEY.into(), opened: 1, ..Default::default() });
            st.dirty = true;
        });
        assert_eq!(problem, None);
        e
    }
    fn at(&self, f: &str) -> PathBuf {
        Path::new(self.0.path()).join(f)
    }
    fn run(&self, args: &[&str]) -> (Option<i32>, Value, String) {
        let o = Command::new(env!("CARGO_BIN_EXE_aoex-ntfr"))
            .args(args)
            .env("AO_HOME", self.at("home"))
            .env("AO_DATA", self.at("data"))
            .env("AO_NOTIFY_CONFIG", self.at("notify.toml"))
            .env("AO_NOTIFY_STATE", self.at("state.json"))
            .env("AO_MONI_BIN", self.at("moni"))
            .env("PD_KEY", "routing")
            .env("PD_TOKEN", "pd-token")
            .output()
            .unwrap();
        (o.status.code(), serde_json::from_slice(&o.stdout).unwrap_or_default(), String::from_utf8_lossy(&o.stderr).into_owned())
    }
    fn moni(&self) -> Vec<String> {
        std::fs::read_to_string(self.at("moni.calls")).unwrap_or_default().lines().map(str::to_string).collect()
    }
}

// tests: sync acknowledgements
#[test]
fn an_acknowledgement_made_in_pagerduty_stops_the_notice_and_acknowledges_the_problem_once() {
    let pd = Mock::start(vec![(200, r#"{"incidents":[{"id":"Q1","status":"acknowledged","acknowledgements":[{"at":"2026-12-14T10:00:00Z","acknowledger":{"summary":"Alice"}}]}]}"#.into())]);
    let e = Estate::new(&pd.base());
    let (code, v, err) = e.run(&["sync", "acknowledgements", "--dry-run", "true", "--output", "json"]);
    assert_eq!((code, v["dry_run"].as_bool(), v["alerts"][0]["action"].as_str()), (Some(0), Some(true), Some("would acknowledge")), "{v} {err}");
    assert!(e.moni().is_empty(), "a dry run acknowledges nothing");
    assert!(e.run(&["list", "notices", "--output", "json"]).1["notices"][0]["acknowledged"].is_null());

    let (code, v, err) = e.run(&["sync", "acknowledgements", "--output", "json"]);
    let row = &v["alerts"][0];
    assert_eq!((code, row["key"].as_str(), row["by"].as_str(), row["action"].as_str()), (Some(0), Some(KEY), Some("Alice"), Some("acknowledged")), "{v} {err}");
    assert_eq!(pd.last().header("authorization"), Some("Token token=pd-token"));
    let n = &e.run(&["list", "notices", "--output", "json"]).1["notices"][0];
    assert_eq!((n["acknowledged"]["by"].as_str(), n["acknowledged"]["via"].as_str()), (Some("Alice"), Some("pagerduty:pd")), "{n}");

    assert_eq!(e.run(&["sync", "acknowledgements", "--output", "json"]).1["alerts"][0]["action"], "none");
    assert_eq!(e.moni(), ["acknowledge problem --trigger disk --asset h1 --comment acknowledged in PagerDuty (pd) by Alice --by pagerduty"]);
}

// tests: sync acknowledgements
#[test]
fn an_api_that_refuses_is_an_error_and_a_channel_without_a_way_back_is_named() {
    let pd = Mock::start(vec![(401, r#"{"error":{"message":"Invalid token"}}"#.into())]);
    let e = Estate::new(&pd.base());
    let (code, v, err) = e.run(&["sync", "acknowledgements", "--output", "json"]);
    assert_eq!((code, v["ok"].as_bool(), v["alerts"][0]["action"].as_str()), (Some(1), Some(false), Some("error")), "{v} {err}");
    assert!(e.moni().is_empty() && e.run(&["list", "notices", "--output", "json"]).1["notices"][0]["acknowledged"].is_null());
    let (code, _, err) = e.run(&["sync", "acknowledgements", "--channel", "hook"]);
    assert!(code != Some(0) && err.contains("a webhook channel"), "{code:?} {err}");
}
