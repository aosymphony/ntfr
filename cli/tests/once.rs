//! ONE MESSAGE FOR A STEP OF A WORKFLOW, however often the step is started: the
//! receiver gets the same key at every start and counts it once. Counted at the
//! receiver, a stand-in that keeps what it takes by its key.

use ntfr_lib::testkit::Mock;
use std::collections::BTreeSet;
use std::process::Command;

fn send(dir: &std::path::Path, url: &str, env: &[(&str, &str)]) {
    std::fs::write(dir.join("notify.toml"), format!("[channel.desk]\nkind = \"webhook\"\nurl = \"{url}\"\n")).unwrap();
    let mut c = Command::new(env!("CARGO_BIN_EXE_aoex-ntfr"));
    c.args(["send", "--event", "wfen.run.failed", "--title", "a run failed", "--channel", "desk"]);
    for k in ["AO_RUN_ID", "AO_STEP_PATH", "AO_STEP_ATTEMPT", "AO_STEP_OWN_MARK"] {
        c.env_remove(k);
    }
    let o = c.env("AO_HOME", dir.join("home")).env("AO_DATA", dir.join("data")).env("AO_NOTIFY_CONFIG", dir.join("notify.toml")).env("AO_NOTIFY_STATE", dir.join("state.json")).envs(env.iter().copied()).output().unwrap();
    assert!(o.status.success(), "{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
}

#[test]
fn a_step_started_again_sends_the_same_message() {
    let (d, m) = (tempfile::tempdir().unwrap(), Mock::start((0..5).map(|_| (200, "{}".to_string())).collect()));
    let of = |step: &'static str, n: &'static str| [("AO_RUN_ID", "r1"), ("AO_STEP_PATH", step), ("AO_STEP_ATTEMPT", n), ("AO_STEP_OWN_MARK", "1")];
    for (step, n) in [("tell", "1"), ("tell", "2"), ("tell-later", "1")] {
        send(d.path(), &m.url("/hook"), &of(step, n));
    }
    let keys: Vec<Option<String>> = m.requests().iter().map(|r| r.header("idempotency-key").map(str::to_string)).collect();
    assert_eq!(keys.len(), 3);
    assert!(keys.iter().all(Option::is_some), "{keys:?}");
    assert_eq!(keys.iter().collect::<BTreeSet<_>>().len(), 2, "two steps, two messages: {keys:?}");
    // a person, and a step that says nothing, sends each time
    send(d.path(), &m.url("/hook"), &[]);
    send(d.path(), &m.url("/hook"), &[("AO_RUN_ID", "r1"), ("AO_STEP_PATH", "tell"), ("AO_STEP_OWN_MARK", "")]);
    assert!(m.requests()[3..].iter().all(|r| r.header("idempotency-key").is_none()));
}
