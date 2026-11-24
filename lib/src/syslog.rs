//! Syslog: an RFC 5424 message over UDP, TCP (RFC 6587 octet counting) or
//! TLS (RFC 5425), the event's facts as structured data; with `format =
//! "cef"` the message part is an ArcSight CEF record for a SIEM.

use std::io::{BufReader, Write};
use std::net::{TcpStream, ToSocketAddrs, UdpSocket};
use std::sync::Arc;

use crate::channels::{timeout, Syslog, SyslogFormat, Transport};
use crate::{Action, Event, Severity};

/// RFC 5424 facility numbers.
pub(crate) fn facility(name: &str) -> Option<u8> {
    let n = match name.trim().to_ascii_lowercase().as_str() {
        "kern" => 0,
        "user" => 1,
        "mail" => 2,
        "daemon" => 3,
        "auth" => 4,
        "syslog" => 5,
        "lpr" => 6,
        "news" => 7,
        "uucp" => 8,
        "cron" => 9,
        "authpriv" => 10,
        "ftp" => 11,
        "ntp" => 12,
        "security" | "audit" => 13,
        "console" => 14,
        "local0" => 16,
        "local1" => 17,
        "local2" => 18,
        "local3" => 19,
        "local4" => 20,
        "local5" => 21,
        "local6" => 22,
        "local7" => 23,
        _ => return None,
    };
    Some(n)
}

/// crit 2 · err 3 · warning 4 · notice 5 (a resolution) · info 6
fn syslog_severity(ev: &Event) -> u8 {
    match (ev.action, ev.severity) {
        (Action::Resolve, _) => 5,
        (_, Severity::Critical) => 2,
        (_, Severity::Error) => 3,
        (_, Severity::Warning) => 4,
        (_, Severity::Info) => 6,
    }
}

/// PRINTUSASCII without spaces, at most `n` characters, `-` when empty.
fn token(s: &str, n: usize) -> String {
    let t: String = s.chars().filter(|c| c.is_ascii_graphic()).take(n).collect();
    if t.is_empty() {
        "-".into()
    } else {
        t
    }
}

fn sd_name(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_graphic() && !matches!(c, '=' | ']' | '"')).take(32).collect()
}

fn sd_value(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"").replace(']', "\\]")
}

fn one_line(s: &str) -> String {
    s.split(['\r', '\n']).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ")
}

fn cef_head(s: &str) -> String {
    one_line(s).replace('\\', "\\\\").replace('|', "\\|")
}

fn cef_ext(s: &str) -> String {
    s.replace('\\', "\\\\").replace('=', "\\=").replace("\r\n", "\\n").replace('\n', "\\n").replace('\r', "\\r")
}

/// The CEF record: `CEF:0|AO|<family>|<version>|<event>|<title>|<0-10>|ext`.
pub fn cef(ev: &Event) -> String {
    let sev = match ev.severity {
        Severity::Info => 3,
        Severity::Warning => 5,
        Severity::Error => 8,
        Severity::Critical => 10,
    };
    let rt = chrono::DateTime::parse_from_rfc3339(&ev.at).map(|t| t.timestamp_millis()).unwrap_or_default();
    let mut ext = vec![format!("rt={rt}"), format!("dvchost={}", cef_ext(&ev.host)), format!("act={}", ev.action.word()), format!("externalId={}", cef_ext(&ev.dedup_key()))];
    if !ev.text.is_empty() {
        ext.push(format!("msg={}", cef_ext(&ev.text)));
    }
    for (i, (k, v)) in ev.fields.iter().take(6).enumerate() {
        ext.push(format!("cs{n}Label={} cs{n}={}", cef_ext(k), cef_ext(v), n = i + 1));
    }
    if let Some(l) = &ev.link {
        ext.push(format!("request={}", cef_ext(l)));
    }
    format!("CEF:0|AO|{}|{}|{}|{}|{sev}|{}", cef_head(&ev.source), env!("CARGO_PKG_VERSION"), cef_head(&ev.name()), cef_head(&ev.title), ext.join(" "))
}

/// The RFC 5424 message (no framing).
pub fn message(s: &Syslog, ev: &Event) -> String {
    let fac = s.facility.as_deref().and_then(facility).unwrap_or(1);
    let pri = fac as u16 * 8 + syslog_severity(ev) as u16;
    let id = s.sd_id.clone().unwrap_or_else(|| "ao@32473".into());
    let mut sd = format!("[{}", sd_name(&id));
    for (k, v) in [("event", ev.name()), ("severity", ev.severity.word().to_string()), ("action", ev.action.word().to_string()), ("dedup", ev.dedup_key())] {
        sd.push_str(&format!(" {k}=\"{}\"", sd_value(&v)));
    }
    for (k, v) in &ev.fields {
        let n = sd_name(k);
        if !n.is_empty() {
            sd.push_str(&format!(" {n}=\"{}\"", sd_value(v)));
        }
    }
    sd.push(']');
    let msg = match s.format {
        SyslogFormat::Rfc5424 => {
            if ev.text.is_empty() {
                ev.head()
            } else {
                format!("{} — {}", ev.head(), one_line(&ev.text))
            }
        }
        SyslogFormat::Cef => cef(ev),
    };
    format!(
        "<{pri}>1 {} {} {} {} {} {sd} {msg}",
        token(&ev.at, 64),
        token(&ev.host, 255),
        token(s.app_name.as_deref().unwrap_or("ao"), 48),
        std::process::id(),
        token(&ev.name(), 32),
    )
}

fn split_address(a: &str, transport: Transport) -> (String, u16) {
    let default = if transport == Transport::Tls { 6514 } else { 514 };
    match a.rsplit_once(':') {
        Some((h, p)) if !h.ends_with(':') => (h.trim_matches(['[', ']']).to_string(), p.parse().unwrap_or(default)),
        _ => (a.to_string(), default),
    }
}

fn tls_config(ca_file: Option<&str>) -> Result<rustls::ClientConfig, String> {
    let mut roots = rustls::RootCertStore::empty();
    match ca_file {
        Some(f) => {
            use rustls::pki_types::pem::PemObject;
            let f = crate::expand(f);
            let certs: Vec<_> = rustls::pki_types::CertificateDer::pem_file_iter(&f).map_err(|e| format!("ca_file {f}: {e}"))?.collect::<Result<_, _>>().map_err(|e| format!("ca_file {f}: {e}"))?;
            if certs.is_empty() {
                return Err(format!("ca_file {f}: no certificate in it"));
            }
            for c in certs {
                roots.add(c).map_err(|e| format!("ca_file {f}: {e}"))?;
            }
        }
        None => roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned()),
    }
    let provider = fndn_tls::provider();
    Ok(rustls::ClientConfig::builder_with_provider(provider).with_safe_default_protocol_versions().map_err(|e| format!("tls: {e}"))?.with_root_certificates(roots).with_no_client_auth())
}

pub(crate) fn send(s: &Syslog, ev: &Event) -> Result<String, String> {
    let line = message(s, ev);
    let (host, port) = split_address(&s.address, s.transport);
    let t = timeout(s.timeout_secs);
    let addr = (host.as_str(), port).to_socket_addrs().map_err(|e| format!("{}: {e}", s.address))?.next().ok_or_else(|| format!("{}: no address", s.address))?;
    match s.transport {
        Transport::Udp => {
            let sock = UdpSocket::bind(if addr.is_ipv6() { "[::]:0" } else { "0.0.0.0:0" }).map_err(|e| e.to_string())?;
            let n = sock.send_to(line.as_bytes(), addr).map_err(|e| format!("udp {addr}: {e}"))?;
            Ok(format!("udp {n} bytes to {addr}"))
        }
        Transport::Tcp | Transport::Tls => {
            let tcp = TcpStream::connect_timeout(&addr, t).map_err(|e| format!("tcp {addr}: {e}"))?;
            tcp.set_write_timeout(Some(t)).ok();
            tcp.set_read_timeout(Some(t)).ok();
            let framed = format!("{} {line}", line.len());
            if s.transport == Transport::Tcp {
                let mut tcp = tcp;
                tcp.write_all(framed.as_bytes()).map_err(|e| format!("tcp {addr}: {e}"))?;
                return Ok(format!("tcp {} bytes to {addr}", framed.len()));
            }
            let cfg = tls_config(s.ca_file.as_deref())?;
            let name = rustls::pki_types::ServerName::try_from(host.clone()).map_err(|e| format!("tls: {host}: {e}"))?;
            let conn = rustls::ClientConnection::new(Arc::new(cfg), name).map_err(|e| format!("tls: {e}"))?;
            let mut tls = rustls::StreamOwned::new(conn, tcp);
            tls.write_all(framed.as_bytes()).and_then(|_| tls.flush()).map_err(|e| format!("tls {addr}: {e}"))?;
            tls.conn.send_close_notify();
            let _ = tls.flush();
            let _ = BufReader::new(&mut tls);
            Ok(format!("tls {} bytes to {addr}", framed.len()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    use std::net::TcpListener;

    fn cfg(address: String, transport: Transport, format: SyslogFormat) -> Syslog {
        Syslog { address, transport, format, facility: Some("local3".into()), app_name: None, sd_id: None, ca_file: None, timeout_secs: Some(5) }
    }

    fn ev() -> Event {
        let mut e = Event::new("wfen", "run.failed", Severity::Error, "run r1 failed").text("step b\nexited 3").field("run", "r1").field("card", "night\"ly]");
        e.at = "2026-10-31T10:00:00Z".into();
        e.host = "h1".into();
        e
    }

    #[test]
    fn an_rfc5424_message_with_structured_data() {
        let m = message(&cfg("x:514".into(), Transport::Udp, SyslogFormat::Rfc5424), &ev());
        // local3 = 19 → 19*8 + err 3 = 155
        assert!(m.starts_with("<155>1 2026-10-31T10:00:00Z h1 ao "), "{m}");
        assert!(m.contains(" wfen.run.failed [ao@32473 event=\"wfen.run.failed\" severity=\"error\" action=\"trigger\" dedup=\"wfen.run:r1\" card=\"night\\\"ly\\]\" run=\"r1\"] [ERROR] run r1 failed — step b exited 3"), "{m}");
    }

    #[test]
    fn a_cef_record_escapes_its_separators() {
        let mut e = ev();
        e.title = "a|b".into();
        let c = cef(&e);
        assert!(c.starts_with(&format!("CEF:0|AO|wfen|{}|wfen.run.failed|a\\|b|8|rt=1793440800000 dvchost=h1 act=trigger externalId=wfen.run:r1 msg=step b\\nexited 3 cs1Label=card cs1=night\"ly]", env!("CARGO_PKG_VERSION"))), "{c}");
    }

    #[test]
    fn udp_and_tcp_deliver() {
        let u = UdpSocket::bind("127.0.0.1:0").unwrap();
        let a = u.local_addr().unwrap().to_string();
        send(&cfg(a, Transport::Udp, SyslogFormat::Cef), &ev()).unwrap();
        let mut b = [0u8; 4096];
        let n = u.recv(&mut b).unwrap();
        let got = String::from_utf8_lossy(&b[..n]).to_string();
        assert!(got.contains(" CEF:0|AO|wfen|"), "{got}");
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let a = l.local_addr().unwrap().to_string();
        let h = std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let mut t = String::new();
            s.read_to_string(&mut t).unwrap();
            t
        });
        send(&cfg(a, Transport::Tcp, SyslogFormat::Rfc5424), &ev()).unwrap();
        let t = h.join().unwrap();
        let (len, rest) = t.split_once(' ').unwrap();
        assert_eq!(len.parse::<usize>().unwrap(), rest.len(), "octet counting: {t}");
    }

    #[test]
    fn tls_negotiates_x25519mlkem768_and_verifies_ml_dsa() {
        fndn_tls::require_openssl_pqc!();
        use fndn_tls::testkit::{CertKind, Mode, OpensslServer, TestPki};
        for kind in [CertKind::EcdsaP256, CertKind::MlDsa65] {
            let pki = TestPki::new(kind).unwrap();
            let srv = OpensslServer::start(&pki, "X25519MLKEM768", Mode::Raw).unwrap();
            let mut c = cfg(format!("127.0.0.1:{}", srv.port()), Transport::Tls, SyslogFormat::Rfc5424);
            c.ca_file = Some(pki.ca_pem.display().to_string());
            let got = send(&c, &ev()).unwrap_or_else(|e| panic!("{kind:?}: {e}"));
            assert!(got.starts_with("tls "), "{got}");
            let h = srv.wait_handshake(std::time::Duration::from_secs(10)).expect("handshake report");
            assert_eq!(h.shared_groups, vec!["X25519MLKEM768".to_string()], "{kind:?}");
            assert_eq!(h.client_groups.first().map(String::as_str), Some("X25519MLKEM768"));
        }
    }
}
