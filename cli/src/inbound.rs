//! What comes IN to the notifier: `receive alerts` (a third party's alerts
//! from a file or stdin, [`ntfr_lib::intake`]), `acknowledge link` (a signed
//! acknowledge link, [`ntfr_lib::acklink`]) and `serve` (the listener for
//! both — switched on only on the USER's decision, not started by any
//! install; `specs/deploy/systemd/ao-ntfr-serve.service` is not enabled).

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use ntfr_lib::{Config, Effective, Event};
use serde_json::{json, Value};

/// The listener's default address: the loopback (a front door proxies to it).
pub const LISTEN: &str = "127.0.0.1:7894";

/// The events of one message dispatched through their routes; one row each.
pub fn take(cfg: &Config, events: &[Event], dry_run: bool) -> Vec<Value> {
    let mut rows = Vec::new();
    for ev in events {
        let eff = match Effective::load(cfg, &ev.source, ev.fields.get("family").map(String::as_str)) {
            Ok(e) => e,
            Err(e) => {
                rows.push(json!({ "event": ev.name(), "dedup_key": ev.dedup_key(), "ok": false, "problem": e }));
                continue;
            }
        };
        if dry_run {
            let ds = eff.preview(ev, chrono::Utc::now());
            rows.push(json!({ "event": ev.name(), "dedup_key": ev.dedup_key(), "severity": ev.severity.word(), "action": ev.action.word(), "title": ev.title, "decisions": crate::decisions_json(&ds), "sent": false, "ok": true }));
            continue;
        }
        let d = eff.dispatch(ev);
        let ok = d.deliveries.iter().all(|x| x.ok);
        let del: Vec<Value> = d.deliveries.iter().map(|x| json!({ "channel": x.channel, "kind": x.kind, "ok": x.ok, "detail": x.detail })).collect();
        rows.push(json!({ "event": ev.name(), "dedup_key": ev.dedup_key(), "severity": ev.severity.word(), "action": ev.action.word(), "title": ev.title, "decisions": crate::decisions_json(&d.decisions), "delivered": del, "problems": d.problems, "ok": ok }));
    }
    rows
}

/// `receive alerts`.
pub fn receive(path: &Path, intake: &str, file: &Path, dry_run: bool, json_out: bool) -> Result<ExitCode, String> {
    let cfg = crate::load(path)?;
    let i = cfg.intake.get(intake).ok_or_else(|| format!("--intake {intake}: no intake `{intake}` ([intake.{intake}] in {})", path.display()))?;
    let body = if file == Path::new("-") {
        let mut b = Vec::new();
        std::io::stdin().take(i.max_bytes() as u64 + 1).read_to_end(&mut b).map_err(|e| format!("stdin: {e}"))?;
        b
    } else {
        std::fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?
    };
    let events = ntfr_lib::intake::events(i, &body)?;
    let rows = take(&cfg, &events, dry_run);
    let ok = rows.iter().all(|r| r["ok"] == true);
    if json_out {
        println!("{}", json!({ "intake": intake, "format": i.format.word(), "dry_run": dry_run, "events": rows, "ok": ok }));
    } else {
        if dry_run {
            println!("DRY RUN — {} event(s) of intake {intake}, nothing sent", rows.len());
        }
        for r in &rows {
            let s = |k: &str| r[k].as_str().unwrap_or("").to_string();
            println!("{} {} [{}] {}", s("action"), s("event"), s("severity"), s("title"));
            for d in r["decisions"].as_array().into_iter().flatten() {
                println!("  route {:<24} {}", d["route"].as_str().unwrap_or(""), d["verdict"].as_str().unwrap_or(""));
            }
            for d in r["delivered"].as_array().into_iter().flatten() {
                println!("  {:<16} {:<12} {}  {}", d["channel"].as_str().unwrap_or(""), d["kind"].as_str().unwrap_or(""), if d["ok"] == true { "ok    " } else { "FAILED" }, d["detail"].as_str().unwrap_or(""));
            }
        }
    }
    Ok(if ok { ExitCode::SUCCESS } else { ExitCode::from(1) })
}

/// Acknowledge what a token names: its open notices (their escalation stops).
pub fn ack_token(cfg: &Config, token: &str, by: Option<&str>, comment: &str, now: i64, dry_run: bool) -> Result<(ntfr_lib::acklink::Claim, Vec<String>), String> {
    let a = cfg.acklink.as_ref().ok_or("no [acklink] in the configuration")?;
    let c = a.verify(token, now)?;
    let who = by.map(str::to_string).filter(|b| !b.trim().is_empty()).unwrap_or_else(|| if c.p.is_empty() { "link".into() } else { c.p.clone() });
    let keys = if dry_run {
        let st = ntfr_lib::State::read(&ntfr_lib::state::path());
        st.notices.iter().filter(|(_, n)| n.dedup_key == c.k && n.open() && n.acked.is_none()).map(|(k, _)| k.clone()).collect()
    } else {
        let (keys, p) = ntfr_lib::state::with(&ntfr_lib::state::path(), now, |st| st.acknowledge(&c.k, &who, "link", comment, now));
        if let Some(p) = p {
            return Err(p);
        }
        keys
    };
    Ok((c, keys))
}

/// `acknowledge link`.
pub fn ack_link(path: &Path, token: &str, by: Option<&str>, comment: &str, dry_run: bool, json_out: bool) -> Result<ExitCode, String> {
    let cfg = crate::load(path)?;
    let (c, keys) = ack_token(&cfg, token, by, comment, chrono::Utc::now().timestamp(), dry_run)?;
    if json_out {
        println!("{}", json!({ "dry_run": dry_run, "dedup_key": c.k, "person": c.p, "acknowledged": keys }));
    } else if keys.is_empty() {
        println!("no open, unacknowledged notice has the dedup key {}", c.k);
    } else {
        println!("{}acknowledged {} ({})", if dry_run { "DRY RUN — would have " } else { "" }, c.k, keys.join(", "));
    }
    Ok(if keys.is_empty() { ExitCode::from(1) } else { ExitCode::SUCCESS })
}

// ── the listener ───────────────────────────────────────────────────────

struct Req {
    method: String,
    path: String,
    query: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

fn read_req(s: &TcpStream, max: usize) -> Result<Req, (u16, String)> {
    let mut r = BufReader::new(s.try_clone().map_err(|e| (500, e.to_string()))?);
    let mut first = String::new();
    r.read_line(&mut first).map_err(|e| (400, e.to_string()))?;
    let mut parts = first.split_whitespace();
    let (method, target) = (parts.next().unwrap_or_default().to_string(), parts.next().unwrap_or_default().to_string());
    let (path, query) = target.split_once('?').map(|(p, q)| (p.to_string(), q.to_string())).unwrap_or((target, String::new()));
    let mut headers = Vec::new();
    let mut len = 0usize;
    for _ in 0..100 {
        let mut line = String::new();
        if r.read_line(&mut line).map_err(|e| (400, e.to_string()))? == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            let (k, v) = (k.trim().to_ascii_lowercase(), v.trim().to_string());
            if k == "content-length" {
                len = v.parse().map_err(|_| (400, "content-length".to_string()))?;
            }
            headers.push((k, v));
        }
    }
    if len > max {
        return Err((413, format!("more than {max} bytes")));
    }
    let mut body = vec![0u8; len];
    r.read_exact(&mut body).map_err(|e| (400, e.to_string()))?;
    Ok(Req { method, path, query, headers, body })
}

fn answer(mut s: &TcpStream, code: u16, ctype: &str, body: &str) {
    let reason = match code {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Payload Too Large",
        _ => "Error",
    };
    let _ = s.write_all(format!("HTTP/1.1 {code} {reason}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes());
}

fn param(q: &str, name: &str) -> Option<String> {
    q.split('&').find_map(|kv| kv.split_once('=').filter(|(k, _)| *k == name).map(|(_, v)| v.replace('+', " ")))
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// One request: (status, content type, body).
pub fn handle(cfg: &Config, method: &str, path: &str, query: &str, headers: &[(String, String)], body: &[u8], now: i64) -> (u16, &'static str, String) {
    const J: &str = "application/json";
    const H: &str = "text/html; charset=utf-8";
    let header = |k: &str| headers.iter().find(|(x, _)| x == k).map(|(_, v)| v.as_str()).unwrap_or("");
    match (method, path) {
        ("GET", "/healthz") => (200, J, json!({ "ok": true }).to_string()),
        (_, p) if p.starts_with("/intake/") => {
            if method != "POST" {
                return (405, J, json!({ "error": "POST" }).to_string());
            }
            let name = &p["/intake/".len()..];
            let Some(i) = cfg.intake.get(name) else { return (404, J, json!({ "error": format!("no intake `{name}`") }).to_string()) };
            let presented = header("authorization").strip_prefix("Bearer ").unwrap_or("");
            match ntfr_lib::intake::key_matches(i, presented) {
                Ok(true) => {}
                Ok(false) => return (401, J, json!({ "error": "the intake's key is wrong or none is configured" }).to_string()),
                Err(e) => return (500, J, json!({ "error": e }).to_string()),
            }
            match ntfr_lib::intake::events(i, body) {
                Ok(evs) => {
                    let rows = take(cfg, &evs, false);
                    let ok = rows.iter().all(|r| r["ok"] == true);
                    // an alert nobody was told is not taken: the sender
                    // brings it again
                    (if ok { 200 } else { 502 }, J, json!({ "intake": name, "events": rows.len(), "ok": ok }).to_string())
                }
                Err(e) => (400, J, json!({ "error": e }).to_string()),
            }
        }
        ("GET", "/ack") => {
            let t = param(query, "t").unwrap_or_default();
            match cfg.acklink.as_ref().ok_or("no acknowledge links here".to_string()).and_then(|a| a.verify(&t, now)) {
                // a GET never acknowledges (a link preview fetches it): the page asks
                Ok(c) => (200, H, format!("<!doctype html><title>Acknowledge</title><p>Acknowledge <b>{}</b>{}?</p><form method=\"post\" action=\"/ack\"><input type=\"hidden\" name=\"t\" value=\"{}\"><button>Acknowledge</button></form>", html_escape(&c.k), if c.p.is_empty() { String::new() } else { format!(" as {}", html_escape(&c.p)) }, html_escape(&t))),
                Err(e) => (403, H, format!("<!doctype html><p>{}</p>", html_escape(&e))),
            }
        }
        ("POST", "/ack") => {
            let t = param(&String::from_utf8_lossy(body), "t").unwrap_or_default();
            match ack_token(cfg, &t, None, "acknowledged by link", now, false) {
                Ok((c, keys)) if keys.is_empty() => (200, H, format!("<!doctype html><p>{} was acknowledged already or is over.</p>", html_escape(&c.k))),
                Ok((c, _)) => (200, H, format!("<!doctype html><p>Acknowledged: {}. The escalation stops.</p>", html_escape(&c.k))),
                Err(e) => (403, H, format!("<!doctype html><p>{}</p>", html_escape(&e))),
            }
        }
        _ => (404, J, json!({ "error": "not here" }).to_string()),
    }
}

/// `serve`: answer until `max` requests were answered (0 = for ever).
pub fn serve(path: &Path, listen: &str, max: u64, port_file: Option<PathBuf>) -> Result<ExitCode, String> {
    let cfg = crate::load(path)?;
    if cfg.intake.is_empty() && cfg.acklink.is_none() {
        return Err(format!("{}: nothing to serve — no [intake.<name>] and no [acklink]", path.display()));
    }
    let addr: SocketAddr = listen.parse().map_err(|e| format!("--listen {listen}: {e}"))?;
    if !addr.ip().is_loopback() {
        return Err(format!("--listen {listen}: the loopback only — the front door proxies to it"));
    }
    let l = TcpListener::bind(addr).map_err(|e| format!("{listen}: {e}"))?;
    let bound = l.local_addr().map_err(|e| e.to_string())?;
    if let Some(p) = port_file {
        std::fs::write(&p, bound.port().to_string()).map_err(|e| format!("{}: {e}", p.display()))?;
    }
    eprintln!("aoex ntfr serve: {bound} — intakes {}; acknowledge links {}", cfg.intake.keys().cloned().collect::<Vec<_>>().join(", "), if cfg.acklink.is_some() { "on" } else { "off" });
    let max_body = cfg.intake.values().map(|i| i.max_bytes()).max().unwrap_or(65536).max(65536);
    let mut n = 0u64;
    for s in l.incoming() {
        let Ok(s) = s else { continue };
        let _ = s.set_read_timeout(Some(Duration::from_secs(10)));
        // the configuration as it is now (an edited file counts at once)
        let cfg = Config::read(path).ok().flatten().unwrap_or_else(|| cfg.clone());
        match read_req(&s, max_body) {
            Ok(r) => {
                let (code, ct, body) = handle(&cfg, &r.method, &r.path, &r.query, &r.headers, &r.body, chrono::Utc::now().timestamp());
                eprintln!("{} {} {code}", r.method, r.path);
                answer(&s, code, ct, &body);
            }
            Err((code, e)) => answer(&s, code, "application/json", &json!({ "error": e }).to_string()),
        }
        n += 1;
        if max > 0 && n >= max {
            break;
        }
    }
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::*;

    // tests: serve
    #[test]
    fn the_listener_takes_a_keyed_intake_and_asks_before_it_acknowledges() {
        std::env::set_var("AO_SERVE_TEST_KEY", "k3y");
        std::env::set_var("AO_SERVE_TEST_ACK", "0123456789abcdef0123456789abcdef");
        let cfg = Config::parse("[intake.prom]\nformat = \"alertmanager\"\nsource = \"prom\"\nkey = \"env:AO_SERVE_TEST_KEY\"\n[acklink]\nbase_url = \"https://ao.example.net/ntfr/ack\"\nkey = \"env:AO_SERVE_TEST_ACK\"\n").unwrap();
        let h = |m: &str, p: &str, q: &str, auth: &str, body: &[u8]| handle(&cfg, m, p, q, &[("authorization".to_string(), auth.to_string())], body, 1000);
        assert_eq!(h("GET", "/healthz", "", "", b"").0, 200);
        assert_eq!(h("POST", "/intake/prom", "", "Bearer wrong", b"{}").0, 401);
        assert_eq!(h("POST", "/intake/none", "", "Bearer k3y", b"{}").0, 404);
        assert_eq!(h("GET", "/intake/prom", "", "Bearer k3y", b"").0, 405);
        let (code, _, body) = h("POST", "/intake/prom", "", "Bearer k3y", b"{}");
        assert_eq!(code, 400, "{body}");
        let t = cfg.acklink.as_ref().unwrap().token("moni.problem:disk/h1", Some("alice"), 900).unwrap();
        let (code, _, page) = h("GET", "/ack", &format!("t={t}"), "", b"");
        assert!(code == 200 && page.contains("<form method=\"post\"") && page.contains("as alice"), "{page}");
        assert_eq!(h("GET", "/ack", "t=forged.x", "", b"").0, 403);
        assert_eq!(h("GET", "/elsewhere", "", "", b"").0, 404);
    }

    /// The channel is down: the sender keeps its alert and brings it again.
    // tests: serve
    #[test]
    fn an_alert_nobody_was_told_is_not_taken() {
        std::env::set_var("AO_SERVE_TEST_KEY", "k3y");
        let d = std::env::temp_dir().join(format!("ntfr-intake-{}", std::process::id()));
        // a file where the state's folder would be: nothing outside this test is written
        std::fs::write(&d, "").unwrap();
        std::env::set_var("AO_NOTIFY_STATE", d.join("state.json"));
        let cfg = Config::parse("[intake.prom]\nformat = \"alertmanager\"\nsource = \"prom\"\nkey = \"env:AO_SERVE_TEST_KEY\"\n[channel.down]\nkind = \"webhook\"\nurl = \"http://127.0.0.1:1/x\"\nretries = 0\n[[route]]\nname = \"all\"\nevents = [\"*\"]\nchannels = [\"down\"]\n").unwrap();
        let alert = br#"{"alerts": [{"status": "firing", "labels": {"alertname": "DiskFull", "instance": "h1", "severity": "critical"}, "annotations": {"summary": "disk full"}, "fingerprint": "f-not-taken"}]}"#;
        let (code, _, body) = handle(&cfg, "POST", "/intake/prom", "", &[("authorization".to_string(), "Bearer k3y".to_string())], alert, 1000);
        assert!(code == 502 && body.contains("\"events\":1"), "{code} {body}");
        std::fs::remove_file(&d).unwrap();
    }
}
