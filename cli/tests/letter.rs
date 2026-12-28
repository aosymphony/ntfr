//! ONE LETTER TO A PERSON OUTSIDE (`send --letter-file -`) through the
//! built command and a stand-in mail server: the mail is the letter and
//! nothing of the estate, and neither its address nor its text comes back
//! in an answer, an error or a file.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::process::{Command, Stdio};

const LINK: &str = "https://shop.example/shop/account/confirm?token=0007-secret";

/// A mail server on a loopback port that takes one conversation and gives
/// back what it was told; `refuse`: it refuses the recipient, naming him.
fn server(refuse: bool) -> (u16, std::thread::JoinHandle<String>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let h = std::thread::spawn(move || {
        let (s, _) = l.accept().unwrap();
        let (mut r, mut w) = (BufReader::new(s.try_clone().unwrap()), s);
        let (mut said, mut data) = (String::new(), false);
        w.write_all(b"220 stand-in\r\n").unwrap();
        loop {
            let mut line = String::new();
            if r.read_line(&mut line).unwrap_or(0) == 0 {
                return said;
            }
            said.push_str(&line);
            let up = line.to_ascii_uppercase();
            let answer = match () {
                _ if data && line != ".\r\n" => continue,
                _ if data => "250 queued for ada@example.org",
                _ if up.starts_with("RCPT") && refuse => "550 ada@example.org is no user here",
                _ if up.starts_with("DATA") => "354 go",
                _ if up.starts_with("QUIT") => "221 bye",
                _ => "250 ok",
            };
            data = up.starts_with("DATA");
            w.write_all(format!("{answer}\r\n").as_bytes()).unwrap();
        }
    });
    (port, h)
}

fn send(dir: &std::path::Path, port: u16, letter: &str, more: &[&str]) -> (Option<i32>, String) {
    std::fs::write(dir.join("notify.toml"), format!("[channel.customers]\nkind = \"smtp\"\nhost = \"127.0.0.1\"\nport = {port}\ntls = \"none\"\nfrom = \"Example Shop <shop@example.com>\"\nto = [\"desk@example.com\"]\n")).unwrap();
    let mut c = Command::new(env!("CARGO_BIN_EXE_aoex-ntfr"))
        .args(["send", "--event", "shpp.account.confirm", "--title", "a letter", "--mail-via", "customers", "--letter-file", "-", "--output", "json"])
        .args(more)
        .env("AO_HOME", dir.join("home"))
        .env("AO_DATA", dir.join("data"))
        .env("AO_NOTIFY_CONFIG", dir.join("notify.toml"))
        .env("AO_NOTIFY_STATE", dir.join("state.json"))
        .env("AO_NOTIFY_EVENT_FAMILIES", "shpp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    c.stdin.take().unwrap().write_all(letter.as_bytes()).unwrap();
    let o = c.wait_with_output().unwrap();
    (o.status.code(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
}

fn letter() -> String {
    serde_json::json!({"to": "ada@example.org", "subject": "E-Mail-Adresse bestätigen", "text": format!("Guten Tag,\n.\n{LINK}\n")}).to_string()
}

/// Nothing below `dir` holds the address or the link.
fn nothing_kept(dir: &std::path::Path) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        if e.path().is_dir() {
            nothing_kept(&e.path());
        } else {
            let t = String::from_utf8_lossy(&std::fs::read(e.path()).unwrap()).to_string();
            assert!(!t.contains("ada@example.org") && !t.contains("0007-secret"), "{}: {t}", e.path().display());
        }
    }
}

// tests: send
#[test]
fn a_letter_is_its_subject_and_its_text_and_the_answer_names_neither_the_reader_nor_the_link() {
    let t = tempfile::tempdir().unwrap();
    let (port, h) = server(false);
    let (code, said) = send(t.path(), port, &letter(), &[]);
    assert_eq!(code, Some(0), "{said}");
    assert!(said.contains("\"ok\":true") && said.contains("customers"), "{said}");
    assert!(!said.contains("ada@") && !said.contains("secret"), "{said}");
    let mail = h.join().unwrap();
    assert!(mail.contains("MAIL FROM:<shop@example.com>") && mail.contains("RCPT TO:<ada@example.org>") && !mail.contains("desk@"), "{mail}");
    assert!(mail.contains("Subject: =?utf-8?B?") && mail.contains(&format!("\r\n..\r\n{LINK}\r\n")), "{mail}");
    let data = mail.split("DATA\r\n").nth(1).unwrap();
    for estate in ["[AO]", "severity", "event:", "X-AO", "host:"] {
        assert!(!data.contains(estate), "{estate}: {data}");
    }
    nothing_kept(t.path());
}

// tests: send
#[test]
fn a_letter_that_is_refused_says_the_step_and_the_code_alone() {
    let t = tempfile::tempdir().unwrap();
    let (port, h) = server(true);
    let (code, said) = send(t.path(), port, &letter(), &[]);
    assert!(code == Some(1) && said.contains("RCPT TO: 550") && !said.contains("ada@") && !said.contains("secret"), "{code:?} {said}");
    h.join().unwrap();
    // what is no letter is refused before anybody is asked, and without its content
    for bad in [r#"{"to": "ada@example.org, eve@example.org", "subject": "s", "text": "0007-secret"}"#, r#"{"to": "ada@example.org", "subject": "s\r\nBcc: eve@example.org", "text": "0007-secret"}"#, r#"{"to": "ada@example.org", "subject": "s", "text": "0007-secret", "cc": "eve@example.org"}"#, "0007-secret ada@"] {
        let (code, said) = send(t.path(), 1, bad, &[]);
        assert!(code != Some(0) && !said.contains("ada@") && !said.contains("eve@") && !said.contains("secret"), "{said}");
    }
    let (code, said) = send(t.path(), 1, &letter(), &["--dry-run", "true"]);
    assert!(code == Some(0) && said.contains("\"sent\":false") && !said.contains("ada@") && !said.contains("secret"), "{said}");
    nothing_kept(t.path());
}
