//! A small SMTP client: one mail per call — EHLO, STARTTLS or implicit TLS
//! when asked, AUTH PLAIN when a username is given, MAIL / RCPT / DATA,
//! QUIT. Enough for a relay, a provider's submission port and mailpit; no
//! pipelining, no attachments.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::Duration;

use crate::channels::timeout;
use crate::{resolve, Event, Smtp, Tls};

enum Stream {
    Plain(TcpStream),
    Tls(Box<rustls::StreamOwned<rustls::ClientConnection, TcpStream>>),
    /// between the plain half and the TLS half of a STARTTLS
    Gone,
}

impl Stream {
    fn write_all(&mut self, b: &[u8]) -> std::io::Result<()> {
        match self {
            Stream::Plain(s) => s.write_all(b),
            Stream::Tls(s) => s.write_all(b).and_then(|_| s.flush()),
            Stream::Gone => Err(std::io::ErrorKind::NotConnected.into()),
        }
    }
    fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Stream::Plain(s) => s.read(b),
            Stream::Tls(s) => s.read(b),
            Stream::Gone => Err(std::io::ErrorKind::NotConnected.into()),
        }
    }
}

struct Conn {
    s: Stream,
    buf: Vec<u8>,
    /// a letter's conversation: an error gives the server's code, never its words
    private: bool,
}

impl Conn {
    /// One line (CRLF stripped).
    fn line(&mut self) -> Result<String, String> {
        loop {
            if let Some(i) = self.buf.windows(2).position(|w| w == b"\r\n") {
                let l: Vec<u8> = self.buf.drain(..i + 2).collect();
                return Ok(String::from_utf8_lossy(&l[..i]).into_owned());
            }
            let mut b = [0u8; 1024];
            let n = self.s.read(&mut b).map_err(|e| format!("read: {e}"))?;
            if n == 0 {
                return Err("the server closed the connection".into());
            }
            self.buf.extend_from_slice(&b[..n]);
        }
    }

    /// A whole reply (multi-line `250-…`): its code and its last line.
    fn reply(&mut self) -> Result<(u16, String), String> {
        loop {
            let l = self.line()?;
            let code: u16 = l.get(..3).and_then(|c| c.parse().ok()).ok_or_else(|| if self.private { "not an SMTP reply".to_string() } else { format!("not an SMTP reply: {l}") })?;
            if l.as_bytes().get(3) != Some(&b'-') {
                return Ok((code, l));
            }
        }
    }

    fn expect(&mut self, want: &[u16], what: &str) -> Result<String, String> {
        let (code, l) = self.reply()?;
        if want.contains(&code) {
            Ok(l)
        } else {
            Err(if self.private { format!("{what}: {code}") } else { format!("{what}: {l}") })
        }
    }

    fn cmd(&mut self, line: &str, want: &[u16], what: &str) -> Result<String, String> {
        self.s.write_all(format!("{line}\r\n").as_bytes()).map_err(|e| format!("{what}: {e}"))?;
        self.expect(want, what)
    }
}

fn tls_wrap(tcp: TcpStream, host: &str) -> Result<Stream, String> {
    let roots = rustls::RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
    let provider = fndn_tls::provider();
    let cfg = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| format!("tls: {e}"))?
        .with_root_certificates(roots)
        .with_no_client_auth();
    let name = rustls::pki_types::ServerName::try_from(host.to_string()).map_err(|e| format!("tls: {host}: {e}"))?;
    let conn = rustls::ClientConnection::new(Arc::new(cfg), name).map_err(|e| format!("tls: {e}"))?;
    Ok(Stream::Tls(Box::new(rustls::StreamOwned::new(conn, tcp))))
}

fn b64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

/// `Name <addr>` or `addr` → `addr`
fn bare(addr: &str) -> &str {
    match (addr.find('<'), addr.rfind('>')) {
        (Some(a), Some(b)) if a < b => &addr[a + 1..b],
        _ => addr.trim(),
    }
}

/// The message: headers, a blank line, the body with CRLF line ends and
/// leading dots doubled.
pub(crate) fn message(s: &Smtp, ev: &Event) -> String {
    let prefix = s.subject_prefix.clone().unwrap_or_else(|| "[AO]".into());
    let tag = if ev.action == crate::Action::Resolve { "resolved" } else { ev.severity.word() };
    let subject = format!("{prefix} [{tag}] {}", ev.title).replace(['\r', '\n'], " ");
    let id = format!("<ao-notify-{}@{}>", random_id(), ev.host);
    let mut m = format!(
        "From: {}\r\nTo: {}\r\nSubject: {subject}\r\nDate: {}\r\nMessage-ID: {id}\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: 8bit\r\nX-AO-Event: {}\r\nX-AO-Severity: {}\r\n\r\n",
        s.from,
        s.to.join(", "),
        rfc2822(&ev.at),
        ev.name(),
        ev.severity.word(),
    );
    stuffed(&mut m, &ev.body());
    m
}

/// `2026-10-30T10:00:00Z` → `30 Oct 2026 10:00:00 +0000`
fn rfc2822(at: &str) -> String {
    const M: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let p = |r: std::ops::Range<usize>| at.get(r).and_then(|x| x.parse::<usize>().ok()).unwrap_or(0);
    let (y, mo, d) = (p(0..4), p(5..7), p(8..10));
    format!("{d} {} {y} {} +0000", M[mo.clamp(1, 12) - 1], at.get(11..19).unwrap_or("00:00:00"))
}

/// Send `ev` as one mail through `s`: `Ok(the server's answer to DATA)`.
pub fn send(s: &Smtp, ev: &Event) -> Result<String, String> {
    deliver(s, &message(s, ev), false)
}

/// A LETTER: a mail to ONE PERSON OUTSIDE the estate. Its subject and its
/// text are the whole mail — no severity, no event, no host of the estate.
/// It may hold what is for its reader alone (a link that confirms an
/// address), so neither its text nor its address stands in an answer.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Letter {
    /// one mail address, bare (`ada@example.org`)
    pub to: String,
    /// one line
    pub subject: String,
    pub text: String,
}

impl Letter {
    /// The letter of a JSON document `{to, subject, text}`. What is wrong
    /// is said without its content.
    pub fn read(json: &str) -> Result<Letter, String> {
        let l: Letter = serde_json::from_str(json).map_err(|e| format!("it is no {{to, subject, text}} (line {}, column {})", e.line(), e.column()))?;
        let bad = |c: char| c.is_whitespace() || c.is_control() || "<>\"(),;:\\[]".contains(c);
        if l.to.chars().any(bad) || l.to.split_once('@').is_none_or(|(n, h)| n.is_empty() || h.is_empty() || h.contains('@')) {
            return Err("`to` is not one mail address".into());
        }
        if l.subject.trim().is_empty() || l.subject.chars().any(char::is_control) {
            return Err("`subject` is one line".into());
        }
        if l.text.trim().is_empty() {
            return Err("`text` is empty".into());
        }
        Ok(l)
    }
}

/// Send `l` through the server and from the sender of `s` (its `to` is not
/// read). An error names the step and the server's code alone: a server
/// that refuses may repeat the address or the text.
pub fn send_letter(s: &Smtp, l: &Letter) -> Result<String, String> {
    let to = Smtp { to: vec![l.to.clone()], ..s.clone() };
    deliver(&to, &letter(&to, l), true)
}

/// A header's text: as it is, or as encoded words (RFC 2047) where it is
/// not plain ASCII; at most 45 bytes of a character boundary in one word.
fn header_text(t: &str) -> String {
    if t.is_ascii() {
        return t.to_string();
    }
    let mut words: Vec<String> = vec![String::new()];
    for c in t.chars() {
        if words.last().map_or(0, String::len) + c.len_utf8() > 45 {
            words.push(String::new());
        }
        words.last_mut().expect("one word").push(c);
    }
    words.iter().map(|w| format!("=?utf-8?B?{}?=", b64(w.as_bytes()))).collect::<Vec<_>>().join("\r\n ")
}

/// The random part of a Message-ID: two mails under one id are one mail to
/// a server that drops doubles.
fn random_id() -> String {
    let mut id = [0u8; 16];
    if std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut id)).is_err() {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        return format!("{}-{t}-{n}", std::process::id());
    }
    id.iter().map(|b| format!("{b:02x}")).collect()
}

/// The letter as a message: From, To, Subject, Date, an id of random
/// digits at the sender's domain, and the text.
fn letter(s: &Smtp, l: &Letter) -> String {
    let id = random_id();
    let domain = bare(&s.from).rsplit('@').next().unwrap_or("localhost");
    let mut m = format!(
        "From: {}\r\nTo: {}\r\nSubject: {}\r\nDate: {}\r\nMessage-ID: <{id}@{domain}>\r\nAuto-Submitted: auto-generated\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: 8bit\r\n\r\n",
        s.from,
        l.to,
        header_text(&l.subject),
        rfc2822(&crate::now_rfc3339()),
    );
    stuffed(&mut m, &l.text);
    m
}

/// The text's lines with CRLF line ends and leading dots doubled.
fn stuffed(m: &mut String, text: &str) {
    for l in text.lines() {
        if l.starts_with('.') {
            m.push('.');
        }
        m.push_str(l);
        m.push_str("\r\n");
    }
}

/// One conversation with the server of `s`: the message `msg` to `s.to`.
/// `private`: what the server says is given as its code alone.
fn deliver(s: &Smtp, msg: &str, private: bool) -> Result<String, String> {
    let t: Duration = timeout(s.timeout_secs);
    let host = s.host();
    let relay = if s.via_relay() { " (the local mail relay — is ao-mail running? `aoex mail show status`)" } else { "" };
    let addrs = (host, s.port()).to_socket_addrs().map_err(|e| format!("smtp {host}:{}: {e}", s.port()))?;
    // the first of its addresses that answers (a host may have one nobody
    // reaches from here)
    let mut tcp = Err(format!("smtp {host}: no address"));
    for a in addrs {
        tcp = TcpStream::connect_timeout(&a, t).map_err(|e| format!("smtp {host}:{}: {e}{relay}", s.port()));
        if tcp.is_ok() {
            break;
        }
    }
    let tcp = tcp?;
    tcp.set_read_timeout(Some(t)).ok();
    tcp.set_write_timeout(Some(t)).ok();
    let stream = match s.tls() {
        Tls::Tls => tls_wrap(tcp, host)?,
        _ => Stream::Plain(tcp),
    };
    let mut c = Conn { s: stream, buf: Vec::new(), private };
    c.expect(&[220], "greeting")?;
    let me = super::hostname();
    c.cmd(&format!("EHLO {me}"), &[250], "EHLO")?;
    if s.tls() == Tls::Starttls {
        c.cmd("STARTTLS", &[220], "STARTTLS")?;
        let Stream::Plain(tcp) = std::mem::replace(&mut c.s, Stream::Gone) else {
            return Err("STARTTLS on a TLS connection".into());
        };
        c.s = tls_wrap(tcp, host)?;
        c.buf.clear();
        c.cmd(&format!("EHLO {me}"), &[250], "EHLO after STARTTLS")?;
    }
    if let Some(u) = &s.username {
        let pw = match &s.password {
            Some(p) => resolve(p)?,
            None => String::new(),
        };
        let token = b64(format!("\0{u}\0{pw}").as_bytes());
        c.cmd(&format!("AUTH PLAIN {token}"), &[235], "AUTH")?;
    }
    c.cmd(&format!("MAIL FROM:<{}>", bare(&s.from)), &[250], "MAIL FROM")?;
    // one refused recipient does not keep the mail from the others
    let (mut taken, mut refused) = (0, Vec::new());
    for r in &s.to {
        let what = if private { "RCPT TO".to_string() } else { format!("RCPT TO {r}") };
        c.s.write_all(format!("RCPT TO:<{}>\r\n", bare(r)).as_bytes()).map_err(|e| format!("{what}: {e}"))?;
        let (code, l) = c.reply()?;
        if matches!(code, 250 | 251) {
            taken += 1;
        } else {
            refused.push(if private { format!("{what}: {code}") } else { format!("{what}: {l}") });
        }
    }
    if taken == 0 {
        return Err(if refused.is_empty() { "the channel names no recipient".into() } else { refused.join("; ") });
    }
    c.cmd("DATA", &[354], "DATA")?;
    c.s.write_all(msg.as_bytes()).map_err(|e| format!("DATA: {e}"))?;
    let said = c.cmd(".", &[250], "end of DATA")?;
    let _ = c.cmd("QUIT", &[221], "QUIT");
    let said: String = if private { said.chars().take(3).collect() } else { said };
    Ok(if refused.is_empty() { said } else { format!("{said}; REFUSED for {} of {}: {}", refused.len(), s.to.len(), refused.join("; ")) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Severity;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;

    #[test]
    fn base64_is_standard() {
        assert_eq!(b64(b"\0u\0p"), "AHUAcA==");
        assert_eq!(b64(b"abc"), "YWJj");
        assert_eq!(b64(b"ab"), "YWI=");
    }

    #[test]
    fn dates_and_addresses() {
        assert_eq!(rfc2822("2026-10-30T10:01:02Z"), "30 Oct 2026 10:01:02 +0000");
        assert_eq!(bare("AO <ao@x.org>"), "ao@x.org");
        assert_eq!(bare(" ao@x.org "), "ao@x.org");
    }

    fn smtp(port: u16) -> Smtp {
        Smtp {
            host: "127.0.0.1".into(),
            port: Some(port),
            tls: Some(Tls::None),
            from: "AO <ao@test>".into(),
            to: vec!["ops@test".into()],
            username: None,
            password: None,
            subject_prefix: None,
            timeout_secs: Some(5),
        }
    }

    /// A scripted SMTP server: what the client said.
    #[test]
    fn one_mail_through_a_plain_relay() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let h = std::thread::spawn(move || {
            let (s, _) = l.accept().unwrap();
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut w = s;
            let mut said = Vec::new();
            w.write_all(b"220 test ESMTP\r\n").unwrap();
            let mut data = false;
            loop {
                let mut line = String::new();
                if r.read_line(&mut line).unwrap() == 0 {
                    break;
                }
                said.push(line.clone());
                if data {
                    if line == ".\r\n" {
                        data = false;
                        w.write_all(b"250 2.0.0 queued as X1\r\n").unwrap();
                    }
                    continue;
                }
                let up = line.to_ascii_uppercase();
                if up.starts_with("EHLO") {
                    w.write_all(b"250-test\r\n250 8BITMIME\r\n").unwrap();
                } else if up.starts_with("DATA") {
                    data = true;
                    w.write_all(b"354 go\r\n").unwrap();
                } else if up.starts_with("QUIT") {
                    w.write_all(b"221 bye\r\n").unwrap();
                    break;
                } else {
                    w.write_all(b"250 ok\r\n").unwrap();
                }
            }
            said.concat()
        });
        let ev = Event::new("wfen", "run.held", Severity::Warning, "run r1 held").text(".starts with a dot").field("run", "r1");
        let said = send(&smtp(port), &ev).unwrap();
        assert!(said.contains("queued as X1"));
        let t = h.join().unwrap();
        assert!(t.contains("MAIL FROM:<ao@test>"), "{t}");
        assert!(t.contains("RCPT TO:<ops@test>"));
        assert!(t.contains("Subject: [AO] [warning] run r1 held"));
        assert!(t.contains("\r\n..starts with a dot\r\n"), "dot-stuffed: {t}");
        assert!(t.contains("run: r1"));
    }

    #[test]
    fn a_refused_recipient_is_an_error() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let (s, _) = l.accept().unwrap();
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut w = s;
            w.write_all(b"220 hi\r\n").unwrap();
            for answer in [&b"250 hi\r\n"[..], b"250 ok\r\n", b"550 no such user\r\n"] {
                let mut line = String::new();
                r.read_line(&mut line).unwrap();
                w.write_all(answer).unwrap();
            }
        });
        let e = send(&smtp(port), &Event::new("ao", "test", Severity::Info, "t")).unwrap_err();
        assert!(e.contains("550 no such user"), "{e}");
    }

    /// `localhost` is ::1 and 127.0.0.1, and the relay listens on the second only.
    #[test]
    fn the_next_address_of_a_host_is_tried() {
        use std::net::ToSocketAddrs;
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        if ("localhost", port).to_socket_addrs().unwrap().next().is_none_or(|a| a.is_ipv4()) {
            eprintln!("SKIP: localhost has no second address before 127.0.0.1 here");
            return;
        }
        std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            s.write_all(b"554 not today\r\n").unwrap();
        });
        let mut s = smtp(port);
        s.host = "localhost".into();
        let e = send(&s, &Event::new("ao", "test", Severity::Info, "t")).unwrap_err();
        assert!(e.contains("554 not today"), "the relay was reached: {e}");
    }

    /// The mailbox of one who left is refused: the others get the mail, and
    /// the delivery says who did not.
    #[test]
    fn one_refused_recipient_does_not_keep_the_mail_from_the_others() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let h = std::thread::spawn(move || {
            let (s, _) = l.accept().unwrap();
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut w = s;
            w.write_all(b"220 hi\r\n").unwrap();
            let mut said = String::new();
            for answer in [&b"250 hi\r\n"[..], b"250 ok\r\n", b"550 no such user\r\n", b"250 ok\r\n", b"354 go\r\n"] {
                let mut line = String::new();
                r.read_line(&mut line).unwrap();
                said.push_str(&line);
                w.write_all(answer).unwrap();
            }
            loop {
                let mut line = String::new();
                if r.read_line(&mut line).unwrap() == 0 || line == ".\r\n" {
                    break;
                }
            }
            let _ = w.write_all(b"250 queued\r\n");
            said
        });
        let mut s = smtp(port);
        s.to = vec!["gone@test".into(), "ops@test".into()];
        let said = send(&s, &Event::new("ao", "test", Severity::Info, "t")).unwrap();
        assert!(said.contains("250 queued") && said.contains("REFUSED for 1 of 2: RCPT TO gone@test: 550 no such user"), "{said}");
        assert!(h.join().unwrap().contains("RCPT TO:<ops@test>\r\nDATA"));
    }

    #[test]
    fn two_mails_of_one_second_have_two_ids() {
        let ev = Event::new("ao", "test", Severity::Info, "t");
        let id = |m: String| m.lines().find(|l| l.starts_with("Message-ID:")).unwrap().to_string();
        assert_ne!(id(message(&smtp(1), &ev)), id(message(&smtp(1), &ev)));
    }
}
