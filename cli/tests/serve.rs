//! THE LISTENER through the built command: `aoex ntfr serve` on a free
//! loopback port (`--listen 127.0.0.1:0 --port-file`), answered over real
//! HTTP — the keyed intake, the health check, the refusals — and many
//! clients at once (the listener answers each, none is lost or hangs).

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const CONFIG: &str = "[intake.prom]\nformat = \"alertmanager\"\nsource = \"prom\"\nkey = \"env:NTFR_SERVE_KEY\"\n";

struct Estate(tempfile::TempDir);

impl Estate {
    fn new() -> Estate {
        let e = Estate(tempfile::tempdir().unwrap());
        std::fs::write(e.at("notify.toml"), CONFIG).unwrap();
        e
    }
    fn at(&self, f: &str) -> PathBuf {
        Path::new(self.0.path()).join(f)
    }
    fn cmd(&self, args: &[&str]) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_aoex-ntfr"));
        c.args(args)
            .env("AO_HOME", self.at("home"))
            .env("AO_DATA", self.at("data"))
            .env("AO_NOTIFY_CONFIG", self.at("notify.toml"))
            .env("AO_NOTIFY_STATE", self.at("state.json"))
            .env("NTFR_SERVE_KEY", "k3y");
        c
    }
    /// `serve` on a free port, stopping after `max` requests: the child and its port.
    fn serve(&self, max: u64) -> (Child, u16) {
        let pf = self.at("port");
        let child = self
            .cmd(&["serve", "--listen", "127.0.0.1:0", "--max-requests", &max.to_string(), "--port-file", pf.to_str().unwrap()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let until = Instant::now() + Duration::from_secs(20);
        loop {
            if let Some(p) = std::fs::read_to_string(&pf).ok().and_then(|s| s.trim().parse().ok()) {
                return (child, p);
            }
            assert!(Instant::now() < until, "serve wrote no port file");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

/// One HTTP request: (status, body).
fn http(port: u16, method: &str, path: &str, auth: Option<&str>, body: &str) -> (u16, String) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    let auth = auth.map(|k| format!("Authorization: Bearer {k}\r\n")).unwrap_or_default();
    write!(s, "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\n{auth}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).unwrap();
    let code = out.split_whitespace().nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
    (code, out.split_once("\r\n\r\n").map(|(_, b)| b.to_string()).unwrap_or_default())
}

fn wait(mut c: Child) -> Option<i32> {
    let until = Instant::now() + Duration::from_secs(30);
    loop {
        if let Some(s) = c.try_wait().unwrap() {
            return s.code();
        }
        if Instant::now() > until {
            let _ = c.kill();
            panic!("serve did not stop after its --max-requests");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

// tests: serve
#[test]
fn serve_answers_the_keyed_intake_over_http_and_refuses_what_it_must() {
    let e = Estate::new();
    let (child, port) = e.serve(5);
    assert_eq!(http(port, "GET", "/healthz", None, "").0, 200);
    assert_eq!(http(port, "POST", "/intake/prom", Some("wrong"), "{}").0, 401);
    assert_eq!(http(port, "POST", "/intake/none", Some("k3y"), "{}").0, 404);
    assert_eq!(http(port, "GET", "/intake/prom", Some("k3y"), "").0, 405);
    let (code, body) = http(port, "POST", "/intake/prom", Some("k3y"), "{}");
    assert_eq!(code, 400, "{body}");
    // the five requests answered: it stops by itself, exit 0
    assert_eq!(wait(child), Some(0));
    // not the loopback, or nothing to serve: refused, no listener
    let o = e.cmd(&["serve", "--listen", "0.0.0.0:0", "--max-requests", "1"]).output().unwrap();
    assert!(!o.status.success() && String::from_utf8_lossy(&o.stderr).contains("loopback"), "{}", String::from_utf8_lossy(&o.stderr));
    std::fs::write(e.at("notify.toml"), "").unwrap();
    let o = e.cmd(&["serve", "--listen", "127.0.0.1:0", "--max-requests", "1"]).output().unwrap();
    assert!(!o.status.success() && String::from_utf8_lossy(&o.stderr).contains("nothing to serve"), "{}", String::from_utf8_lossy(&o.stderr));
}

// tests: serve
#[test]
fn serve_parallel_clients_stress() {
    // 16 clients × 10 requests at once on one listener: every request is
    // answered with its own status, then the listener stops at its count
    const CLIENTS: u64 = 16;
    const EACH: u64 = 10;
    let e = Estate::new();
    let (child, port) = e.serve(CLIENTS * EACH);
    let clients: Vec<_> = (0..CLIENTS)
        .map(|i| {
            std::thread::spawn(move || {
                for j in 0..EACH {
                    match (i + j) % 3 {
                        0 => assert_eq!(http(port, "GET", "/healthz", None, "").0, 200),
                        1 => assert_eq!(http(port, "POST", "/intake/prom", Some("wrong"), "{}").0, 401),
                        _ => assert_eq!(http(port, "POST", "/intake/prom", Some("k3y"), "{}").0, 400),
                    }
                }
            })
        })
        .collect();
    for c in clients {
        c.join().unwrap();
    }
    assert_eq!(wait(child), Some(0));
}
