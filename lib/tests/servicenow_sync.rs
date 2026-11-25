//! THE TWO-WAY SERVICENOW LINK through the library's public surface, against
//! a fake instance on the loopback that answers with the recorded responses
//! of `tests/fixtures/servicenow/` (no ServiceNow instance is reachable from
//! the lab): a moni problem opens an incident, `sync` reads it back In
//! Progress and acknowledges the AO problem once with number and state, the
//! resolution resolves it.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use ntfr_lib::servicenow::sync;
use ntfr_lib::{send_with, Config, Event, Severity, State};

fn fixture(name: &str) -> String {
    std::fs::read_to_string(format!("{}/tests/fixtures/servicenow/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

/// A fake instance: the answer by method and path prefix; every request kept.
fn fake() -> (String, Arc<Mutex<Vec<String>>>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    let got = Arc::new(Mutex::new(Vec::new()));
    let g = got.clone();
    std::thread::spawn(move || {
        for s in l.incoming() {
            let Ok(s) = s else { return };
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut first = String::new();
            if r.read_line(&mut first).is_err() {
                continue;
            }
            let mut len = 0;
            loop {
                let mut h = String::new();
                if r.read_line(&mut h).is_err() || h == "\r\n" || h.is_empty() {
                    break;
                }
                if let Some(v) = h.to_ascii_lowercase().strip_prefix("content-length:") {
                    len = v.trim().parse().unwrap_or(0);
                }
            }
            let mut body = vec![0u8; len];
            let _ = r.read_exact(&mut body);
            let line = first.trim().to_string();
            g.lock().unwrap().push(format!("{line} {}", String::from_utf8_lossy(&body)));
            let (code, text) = if line.starts_with("GET /api/now/table/incident?") {
                (200, fixture("incident-query-empty.json"))
            } else if line.starts_with("POST /api/now/table/incident ") {
                (201, fixture("incident-create.json"))
            } else if line.starts_with("GET /api/now/table/incident/") {
                (200, fixture("incident-get-inprogress.json"))
            } else if line.starts_with("PATCH /api/now/table/incident/") {
                (200, fixture("incident-resolved.json"))
            } else {
                (404, r#"{"error":{"message":"No Record found"},"status":"failure"}"#.to_string())
            };
            let mut s = s;
            let _ = s.write_all(format!("HTTP/1.1 {code} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}", text.len()).as_bytes());
        }
    });
    (base, got)
}

#[test]
fn a_problem_opens_an_incident_comes_back_acknowledged_and_is_resolved() {
    // tests: sync tickets, send
    let (base, got) = fake();
    std::env::set_var("AO_NTFR_IT_SN_PW", "it-pw");
    let cfg = Config::parse(&format!("[channel.snow]\nkind = \"servicenow\"\nmode = \"incident\"\ninstance = \"{base}\"\nusername = \"ao\"\npassword = \"env:AO_NTFR_IT_SN_PW\"\nretries = 0\n")).unwrap();
    let ch = &cfg.channel["snow"];
    let mut st = State::default();
    let open = Event::new("moni", "problem.opened", Severity::Error, "disk full on h1").field("trigger", "disk").field("asset", "h1");
    assert_eq!(send_with(ch, "snow", &open, &mut st).unwrap(), "opened INC0010042");
    let acks = Mutex::new(Vec::new());
    let ack = |t: &str, a: &str, c: &str| {
        acks.lock().unwrap().push(format!("{t} {a} {c}"));
        Ok("ok".to_string())
    };
    let rows = sync(&cfg, None, &mut st, false, &ack);
    assert_eq!((rows[0].number.as_deref(), rows[0].state.as_deref(), rows[0].action.as_str()), (Some("INC0010042"), Some("In Progress"), "acknowledge"));
    assert_eq!(acks.lock().unwrap().as_slice(), ["disk h1 ServiceNow INC0010042: In Progress (assigned to Beth Anglin)"]);
    assert_eq!(sync(&cfg, None, &mut st, false, &ack)[0].action, "none", "once");
    let done = Event::new("moni", "problem.resolved", Severity::Info, "disk ok").field("trigger", "disk").field("asset", "h1");
    assert_eq!(send_with(ch, "snow", &done, &mut st).unwrap(), "resolved INC0010042");
    assert!(st.open.is_empty());
    let reqs = got.lock().unwrap().clone();
    assert!(reqs.last().unwrap().starts_with("PATCH /api/now/table/incident/9d385017c611228701d22104cc95c371") && reqs.last().unwrap().contains("\"state\":\"6\""), "{reqs:?}");
    assert!(reqs.iter().all(|r| !r.contains("it-pw")));
}
