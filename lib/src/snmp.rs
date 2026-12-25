//! SNMP notifications: an event sent as an SNMPv2-Trap or an InformRequest
//! (RFC 3416) over UDP to a network management station — SNMPv2c with a
//! community, or SNMPv3 with the user-based security model (RFC 3414:
//! HMAC-SHA-1-96, RFC 7860: HMAC-SHA-256-192 and HMAC-SHA-512-384
//! authentication; RFC 3826: AES-128-CFB privacy).
//!
//! The notification: `sysUpTime.0`, `snmpTrapOID.0` (`<enterprise_oid>.0.1`
//! a trigger, `.0.2` a resolution) and the event's facts as the objects
//! `<enterprise_oid>.1.1.0` … `.1.10.0` (`specs/mibs/AO-NOTIFICATION-MIB.txt`).
//!
//! An inform waits for the station's Response and is sent again `retries`
//! times; a trap is sent once and nothing answers it. An SNMPv3 trap is
//! sent with this sender as the authoritative engine (its engine id, its
//! boots and time in the message); an SNMPv3 inform — where the receiver is
//! authoritative and must be discovered first — is refused by
//! [`problems`].
//!
//! Send-only: the fleet's SNMP client (reads, walks, the trap receiver) is
//! obsv's `obsv-lib-systems-snmp`; this crate is the notifier the open
//! workflow core links and stands below it.

use std::net::{ToSocketAddrs, UdpSocket};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::channels::{timeout, Snmp, SnmpAuth, SnmpVersion};
use crate::{resolve, Action, Event, Severity};

/// The documentation enterprise number (RFC 5612) — the default of
/// `enterprise_oid`; an estate sets the subtree of its own number.
pub const DEFAULT_ENTERPRISE_OID: &str = "1.3.6.1.4.1.32473.1";
const SYS_UPTIME: &[u32] = &[1, 3, 6, 1, 2, 1, 1, 3, 0];
const SNMP_TRAP_OID: &[u32] = &[1, 3, 6, 1, 6, 3, 1, 1, 4, 1, 0];
/// `snmpEngineTime` counts from here (2026-01-01T00:00:00Z) with
/// `snmpEngineBoots` 1: both only ever grow from one call to the next, so
/// a station that has seen an earlier trap takes the next one as timely.
const ENGINE_EPOCH: u64 = 1_767_225_600;
const TAG_TRAP: u8 = 0xA7;
const TAG_INFORM: u8 = 0xA6;
const TAG_RESPONSE: u8 = 0xA2;

// ── BER ──────────────────────────────────────────────────────────────

fn ber_tlv(tag: u8, body: &[u8]) -> Vec<u8> {
    let mut out = vec![tag];
    let n = body.len();
    if n < 0x80 {
        out.push(n as u8);
    } else {
        let b = n.to_be_bytes();
        let skip = b.iter().take_while(|x| **x == 0).count();
        out.push(0x80 | (b.len() - skip) as u8);
        out.extend_from_slice(&b[skip..]);
    }
    out.extend_from_slice(body);
    out
}

fn ber_int_tagged(tag: u8, v: i64) -> Vec<u8> {
    let b = v.to_be_bytes();
    let mut i = 0;
    // the shortest two's complement form
    while i < 7 && ((b[i] == 0 && b[i + 1] & 0x80 == 0) || (b[i] == 0xFF && b[i + 1] & 0x80 != 0)) {
        i += 1;
    }
    ber_tlv(tag, &b[i..])
}

fn ber_int(v: i64) -> Vec<u8> {
    ber_int_tagged(0x02, v)
}

fn ber_octets(b: &[u8]) -> Vec<u8> {
    ber_tlv(0x04, b)
}

fn ber_seq(parts: &[Vec<u8>]) -> Vec<u8> {
    ber_tlv(0x30, &parts.concat())
}

fn encode_oid(arcs: &[u32]) -> Vec<u8> {
    let mut body = Vec::new();
    let first = arcs.first().copied().unwrap_or(0) * 40 + arcs.get(1).copied().unwrap_or(0);
    for a in std::iter::once(first).chain(arcs.iter().skip(2).copied()) {
        let mut chunk = vec![(a & 0x7F) as u8];
        let mut rest = a >> 7;
        while rest > 0 {
            chunk.push((rest & 0x7F) as u8 | 0x80);
            rest >>= 7;
        }
        chunk.reverse();
        body.extend(chunk);
    }
    ber_tlv(0x06, &body)
}

/// `1.3.6.1.4.1.32473.1` → its arcs (at least two, the first 0–2).
pub fn parse_oid(s: &str) -> Option<Vec<u32>> {
    let arcs: Option<Vec<u32>> = s.trim().trim_start_matches('.').split('.').map(|a| a.parse().ok()).collect();
    let arcs = arcs?;
    (arcs.len() >= 2 && arcs[0] <= 2 && (arcs[0] == 2 || arcs[1] < 40)).then_some(arcs)
}

/// One element read: `(tag, body, rest)`.
fn ber_read(b: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    let (&tag, r) = b.split_first()?;
    let (&l, r) = r.split_first()?;
    let (n, r) = if l < 0x80 {
        (l as usize, r)
    } else {
        let k = (l & 0x7F) as usize;
        if k == 0 || k > 4 || r.len() < k {
            return None;
        }
        (r[..k].iter().fold(0usize, |a, x| (a << 8) | *x as usize), &r[k..])
    };
    (r.len() >= n).then(|| (tag, &r[..n], &r[n..]))
}

fn ber_sint(v: &[u8]) -> i64 {
    v.iter().fold(if v.first().is_some_and(|b| b & 0x80 != 0) { -1i64 } else { 0 }, |a, b| (a << 8) | *b as i64)
}

// ── the notification ─────────────────────────────────────────────────

/// A string cut to `n` bytes on a character boundary.
fn cut(s: &str, n: usize) -> &str {
    if s.len() <= n {
        return s;
    }
    let mut e = n;
    while !s.is_char_boundary(e) {
        e -= 1;
    }
    &s[..e]
}

fn severity_number(s: Severity) -> i64 {
    match s {
        Severity::Info => 1,
        Severity::Warning => 2,
        Severity::Error => 3,
        Severity::Critical => 4,
    }
}

/// Hundredths of a second since the host booted (0 where it cannot be read).
fn uptime_ticks() -> u32 {
    std::fs::read_to_string("/proc/uptime").ok().and_then(|t| t.split_whitespace().next().and_then(|s| s.parse::<f64>().ok())).map(|s| ((s * 100.0) as u64 & 0xFFFF_FFFF) as u32).unwrap_or(0)
}

fn bind(oid: &[u32], value: Vec<u8>) -> Vec<u8> {
    ber_seq(&[encode_oid(oid), value])
}

/// The variable bindings of `ev` under `base`.
fn bindings(base: &[u32], ev: &Event, ticks: u32) -> Vec<Vec<u8>> {
    let under = |tail: &[u32]| [base, tail].concat();
    let text = |n: u32, s: &str, max: usize| bind(&under(&[1, n, 0]), ber_octets(cut(s, max).as_bytes()));
    let trap = under(&[0, if ev.action == Action::Resolve { 2 } else { 1 }]);
    let fields = ev.fields.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("; ");
    vec![
        bind(SYS_UPTIME, ber_int_tagged(0x43, ticks as i64)),
        bind(SNMP_TRAP_OID, encode_oid(&trap)),
        text(1, &ev.source, 64),
        text(2, &ev.name(), 128),
        bind(&under(&[1, 3, 0]), ber_int(severity_number(ev.severity))),
        text(4, &ev.title, 255),
        text(5, &ev.text, 400),
        text(6, &ev.host, 255),
        text(7, &ev.at, 64),
        text(8, &ev.dedup_key(), 255),
        text(9, ev.link.as_deref().unwrap_or(""), 255),
        text(10, &fields, 400),
    ]
}

fn pdu(tag: u8, request_id: i32, binds: &[Vec<u8>]) -> Vec<u8> {
    ber_tlv(tag, &[ber_int(request_id as i64), ber_int(0), ber_int(0), ber_seq(binds)].concat())
}

fn v2c_message(community: &str, pdu: Vec<u8>) -> Vec<u8> {
    ber_seq(&[ber_int(1), ber_octets(community.as_bytes()), pdu])
}

// ── SNMPv3 USM ───────────────────────────────────────────────────────

impl SnmpAuth {
    fn digest(self) -> &'static aws_lc_rs::digest::Algorithm {
        match self {
            SnmpAuth::Sha1 => &aws_lc_rs::digest::SHA1_FOR_LEGACY_USE_ONLY,
            SnmpAuth::Sha256 => &aws_lc_rs::digest::SHA256,
            SnmpAuth::Sha512 => &aws_lc_rs::digest::SHA512,
        }
    }
    fn hmac(self) -> aws_lc_rs::hmac::Algorithm {
        match self {
            SnmpAuth::Sha1 => aws_lc_rs::hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY,
            SnmpAuth::Sha256 => aws_lc_rs::hmac::HMAC_SHA256,
            SnmpAuth::Sha512 => aws_lc_rs::hmac::HMAC_SHA512,
        }
    }
    /// the length of the truncated authentication code
    fn mac_len(self) -> usize {
        match self {
            SnmpAuth::Sha1 => 12,
            SnmpAuth::Sha256 => 24,
            SnmpAuth::Sha512 => 48,
        }
    }
}

/// RFC 3414 A.2: the password stretched over one megabyte, hashed, then
/// bound to the engine (`H(Ku ‖ engine id ‖ Ku)`).
pub fn localized_key(auth: SnmpAuth, password: &[u8], engine_id: &[u8]) -> Vec<u8> {
    let mut ctx = aws_lc_rs::digest::Context::new(auth.digest());
    if !password.is_empty() {
        let mut block = [0u8; 64];
        let mut at = 0usize;
        for _ in 0..(1_048_576 / 64) {
            for b in block.iter_mut() {
                *b = password[at % password.len()];
                at += 1;
            }
            ctx.update(&block);
        }
    }
    let ku = ctx.finish();
    let mut ctx = aws_lc_rs::digest::Context::new(auth.digest());
    ctx.update(ku.as_ref());
    ctx.update(engine_id);
    ctx.update(ku.as_ref());
    ctx.finish().as_ref().to_vec()
}

/// The engine id of this sender: the configured hex, else the enterprise
/// number of `base` and the host's name as text (RFC 3411 format 4).
pub fn engine_id(s: &Snmp, base: &[u32], host: &str) -> Result<Vec<u8>, String> {
    if let Some(h) = &s.engine_id {
        let h = h.trim().trim_start_matches("0x").replace([':', ' '], "");
        let bytes: Option<Vec<u8>> = (0..h.len()).step_by(2).map(|i| h.get(i..i + 2).and_then(|p| u8::from_str_radix(p, 16).ok())).collect();
        return match bytes {
            Some(b) if (5..=32).contains(&b.len()) && h.len() % 2 == 0 => Ok(b),
            _ => Err("engine_id: 5 to 32 octets in hex".into()),
        };
    }
    let pen = if base.starts_with(&[1, 3, 6, 1, 4, 1]) { base.get(6).copied().unwrap_or(32473) } else { 32473 };
    let mut id = (pen | 0x8000_0000).to_be_bytes().to_vec();
    id.push(4);
    id.extend_from_slice(cut(if host.is_empty() { "ao" } else { host }, 27).as_bytes());
    Ok(id)
}

struct Usm<'a> {
    user: &'a str,
    auth: SnmpAuth,
    auth_key: Vec<u8>,
    /// the localized privacy key (AES-128: its first 16 octets)
    priv_key: Option<Vec<u8>>,
    engine_id: Vec<u8>,
    boots: u32,
    time: u32,
    salt: [u8; 8],
}

fn v3_message(u: &Usm, msg_id: i32, pdu: Vec<u8>) -> Result<Vec<u8>, String> {
    let scoped = ber_seq(&[ber_octets(&u.engine_id), ber_octets(b""), pdu]);
    let (data, priv_params) = match &u.priv_key {
        Some(k) => {
            use aws_lc_rs::cipher::{EncryptingKey, EncryptionContext, UnboundCipherKey, AES_128};
            let mut iv = [0u8; 16];
            iv[..4].copy_from_slice(&u.boots.to_be_bytes());
            iv[4..8].copy_from_slice(&u.time.to_be_bytes());
            iv[8..].copy_from_slice(&u.salt);
            let key = UnboundCipherKey::new(&AES_128, &k[..16]).map_err(|_| "snmp: the privacy key".to_string())?;
            let key = EncryptingKey::cfb128(key).map_err(|_| "snmp: aes-128-cfb".to_string())?;
            let mut buf = scoped;
            key.less_safe_encrypt(&mut buf, EncryptionContext::Iv128(iv.into())).map_err(|_| "snmp: encryption failed".to_string())?;
            (ber_octets(&buf), u.salt.to_vec())
        }
        None => (scoped, Vec::new()),
    };
    let flags = 0x01 | if u.priv_key.is_some() { 0x02 } else { 0 };
    let zeros = vec![0u8; u.auth.mac_len()];
    let build = |mac: &[u8]| {
        let sec = ber_seq(&[ber_octets(&u.engine_id), ber_int(u.boots as i64), ber_int(u.time as i64), ber_octets(u.user.as_bytes()), ber_octets(mac), ber_octets(&priv_params)]);
        ber_seq(&[ber_int(3), ber_seq(&[ber_int(msg_id as i64), ber_int(65507), ber_octets(&[flags]), ber_int(3)]), ber_octets(&sec), data.clone()])
    };
    let unsigned = build(&zeros);
    let key = aws_lc_rs::hmac::Key::new(u.auth.hmac(), &u.auth_key);
    let mac = aws_lc_rs::hmac::sign(&key, &unsigned);
    Ok(build(&mac.as_ref()[..u.auth.mac_len()]))
}

// ── the channel ──────────────────────────────────────────────────────

/// What is missing or wrong with the channel.
pub(crate) fn problems(s: &Snmp) -> Vec<String> {
    let mut out = Vec::new();
    if s.address.trim().is_empty() {
        out.push("`address` (host:port, default port 162) is missing".into());
    }
    if let Some(o) = &s.enterprise_oid {
        if parse_oid(o).is_none_or(|a| a.len() < 7) {
            out.push(format!("enterprise_oid `{o}`: a numeric OID under an enterprise number (1.3.6.1.4.1.<number>…)"));
        }
    }
    match s.version {
        SnmpVersion::V2c => {
            if s.community.is_none() {
                out.push("`community` is missing (version 2c)".into());
            }
            if s.user.is_some() || s.auth_password.is_some() || s.priv_password.is_some() {
                out.push("user, auth_password, priv_password: version = \"3\" only".into());
            }
        }
        SnmpVersion::V3 => {
            if s.community.is_some() {
                out.push("`community`: version = \"2c\" only".into());
            }
            if s.user.as_deref().is_none_or(|u| u.is_empty() || u.len() > 32) {
                out.push("`user` (1 to 32 characters) is missing (version 3)".into());
            }
            if s.auth_password.is_none() {
                out.push("`auth_password` is missing: a version 3 notification is always authenticated here".into());
            }
            if s.inform {
                out.push("inform = true with version = \"3\" is not built: the receiver is the authoritative engine of an inform and must be discovered first — send a trap, or an inform with version = \"2c\"".into());
            }
            if s.engine_id.is_some() {
                if let Err(e) = engine_id(s, &[], "") {
                    out.push(e);
                }
            }
        }
    }
    out
}

fn split_address(a: &str) -> (String, u16) {
    match a.rsplit_once(':') {
        Some((h, p)) if !h.ends_with(':') && !h.is_empty() => (h.trim_matches(['[', ']']).to_string(), p.parse().unwrap_or(162)),
        _ => (a.trim_matches(['[', ']']).to_string(), 162),
    }
}

fn base_oid(s: &Snmp) -> Result<Vec<u32>, String> {
    let o = s.enterprise_oid.as_deref().unwrap_or(DEFAULT_ENTERPRISE_OID);
    parse_oid(o).ok_or_else(|| format!("enterprise_oid `{o}`: not a numeric OID"))
}

fn request_id(ev: &Event, now: Duration) -> i32 {
    let mut h = now.subsec_nanos() ^ std::process::id().rotate_left(16);
    for b in ev.dedup_key().bytes() {
        h = h.rotate_left(5) ^ b as u32;
    }
    (h & 0x7FFF_FFFF) as i32
}

/// The datagram of `ev` for channel `s` at `now` (since the Unix epoch).
pub fn datagram(s: &Snmp, ev: &Event, now: Duration, ticks: u32) -> Result<(Vec<u8>, i32), String> {
    let base = base_oid(s)?;
    let id = request_id(ev, now);
    let pdu = pdu(if s.inform { TAG_INFORM } else { TAG_TRAP }, id, &bindings(&base, ev, ticks));
    let msg = match s.version {
        SnmpVersion::V2c => v2c_message(&resolve(s.community.as_deref().ok_or("community is missing")?)?, pdu),
        SnmpVersion::V3 => {
            let auth = s.auth_protocol;
            let engine = engine_id(s, &base, &ev.host)?;
            let pass = resolve(s.auth_password.as_deref().ok_or("auth_password is missing")?)?;
            if pass.len() < 8 {
                return Err("auth_password: at least 8 characters (RFC 3414)".into());
            }
            let priv_key = match &s.priv_password {
                Some(p) => {
                    let p = resolve(p)?;
                    if p.len() < 8 {
                        return Err("priv_password: at least 8 characters (RFC 3414)".into());
                    }
                    Some(localized_key(auth, p.as_bytes(), &engine))
                }
                None => None,
            };
            let secs = now.as_secs().saturating_sub(ENGINE_EPOCH);
            let mut salt = [0u8; 8];
            salt[..4].copy_from_slice(&now.subsec_nanos().to_be_bytes());
            salt[4..].copy_from_slice(&(id as u32 ^ std::process::id()).to_be_bytes());
            let u = Usm { user: s.user.as_deref().ok_or("user is missing")?, auth, auth_key: localized_key(auth, pass.as_bytes(), &engine), priv_key, engine_id: engine, boots: 1 + (secs >> 31) as u32, time: (secs & 0x7FFF_FFFF) as u32, salt };
            v3_message(&u, id, pdu)?
        }
    };
    Ok((msg, id))
}

/// Is `d` the Response to the inform `id` (SNMPv2c)?
fn is_response(d: &[u8], id: i32) -> bool {
    (|| {
        let (_, msg, _) = ber_read(d)?;
        let (_, _version, r) = ber_read(msg)?;
        let (_, _community, r) = ber_read(r)?;
        let (tag, pdu, _) = ber_read(r)?;
        let (_, rid, r) = ber_read(pdu)?;
        let (_, status, _) = ber_read(r)?;
        Some(tag == TAG_RESPONSE && ber_sint(rid) == id as i64 && ber_sint(status) == 0)
    })()
    .unwrap_or(false)
}

pub(crate) fn send(s: &Snmp, ev: &Event) -> Result<String, String> {
    let p = problems(s);
    if !p.is_empty() {
        return Err(p.join("; "));
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let (msg, id) = datagram(s, ev, now, uptime_ticks())?;
    if msg.len() > 65507 {
        return Err(format!("snmp: the notification is {} bytes, more than one datagram", msg.len()));
    }
    let (host, port) = split_address(&s.address);
    let addr = (host.as_str(), port).to_socket_addrs().map_err(|e| format!("{}: {e}", s.address))?.next().ok_or_else(|| format!("{}: no address", s.address))?;
    let sock = UdpSocket::bind(if addr.is_ipv6() { "[::]:0" } else { "0.0.0.0:0" }).map_err(|e| e.to_string())?;
    let version = if s.version == SnmpVersion::V3 { "v3" } else { "v2c" };
    if !s.inform {
        let n = sock.send_to(&msg, addr).map_err(|e| format!("udp {addr}: {e}"))?;
        return Ok(format!("snmp {version} trap, {n} bytes to {addr}"));
    }
    sock.connect(addr).map_err(|e| format!("udp {addr}: {e}"))?;
    sock.set_read_timeout(Some(timeout(s.timeout_secs))).ok();
    let tries = 1 + s.retries.unwrap_or(2);
    let mut buf = [0u8; 65535];
    for _ in 0..tries {
        sock.send(&msg).map_err(|e| format!("udp {addr}: {e}"))?;
        let deadline = std::time::Instant::now() + timeout(s.timeout_secs);
        while std::time::Instant::now() < deadline {
            match sock.recv(&mut buf) {
                Ok(n) if is_response(&buf[..n], id) => return Ok(format!("snmp {version} inform, {} bytes to {addr}, acknowledged", msg.len())),
                Ok(_) => continue,
                Err(_) => break,
            }
        }
    }
    Err(format!("snmp inform to {addr}: no response in {tries} attempt(s) of {} s", timeout(s.timeout_secs).as_secs()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(address: &str) -> Snmp {
        crate::Config::parse(&format!("[channel.n]\nkind = \"snmp\"\naddress = \"{address}\"\ncommunity = \"env:NTFR_TEST_SNMP_COMMUNITY\"\ntimeout_secs = 2\nretries = 1\n")).map(|c| match c.channel.get("n") {
            Some(crate::channels::Channel::Snmp(s)) => s.clone(),
            _ => panic!("not an snmp channel"),
        })
        .unwrap()
    }

    fn ev() -> Event {
        let mut e = Event::new("pkgm", "pack.failed", Severity::Error, "pack p1 failed").text("target full").field("package", "p1");
        e.at = "2026-10-31T10:00:00Z".into();
        e.host = "h1".into();
        e
    }

    /// The varbinds of a PDU body as `(dotted oid, tag, value)`.
    fn decode_binds(pdu: &[u8]) -> Vec<(String, u8, Vec<u8>)> {
        let (_, _id, r) = ber_read(pdu).unwrap();
        let (_, _st, r) = ber_read(r).unwrap();
        let (_, _ix, r) = ber_read(r).unwrap();
        let (_, mut list, _) = ber_read(r).unwrap();
        let mut out = Vec::new();
        while !list.is_empty() {
            let (_, vb, rest) = ber_read(list).unwrap();
            let (t, o, v) = ber_read(vb).unwrap();
            assert_eq!(t, 0x06);
            let mut arcs = vec![(o[0] / 40) as u32, (o[0] % 40) as u32];
            let mut cur = 0u32;
            for b in &o[1..] {
                cur = (cur << 7) | (*b & 0x7F) as u32;
                if b & 0x80 == 0 {
                    arcs.push(cur);
                    cur = 0;
                }
            }
            let (vt, vv, _) = ber_read(v).unwrap();
            out.push((arcs.iter().map(u32::to_string).collect::<Vec<_>>().join("."), vt, vv.to_vec()));
            list = rest;
        }
        out
    }

    fn with_community<T>(f: impl FnOnce() -> T) -> T {
        std::env::set_var("NTFR_TEST_SNMP_COMMUNITY", "ops-ro");
        f()
    }

    #[test]
    fn integers_lengths_and_oids_encode_as_ber() {
        assert_eq!(ber_int(0), [2, 1, 0]);
        assert_eq!(ber_int(127), [2, 1, 127]);
        assert_eq!(ber_int(128), [2, 2, 0, 128]);
        assert_eq!(ber_int(-1), [2, 1, 0xFF]);
        assert_eq!(ber_int(-129), [2, 2, 0xFF, 0x7F]);
        assert_eq!(encode_oid(&[1, 3, 6, 1, 4, 1, 32473, 1]), [6, 9, 0x2B, 6, 1, 4, 1, 0x81, 0xFD, 0x59, 1]);
        assert_eq!(ber_octets(&[7u8; 200])[..3], [4, 0x81, 200]);
        assert_eq!(ber_octets(&[7u8; 300])[..4], [4, 0x82, 1, 44]);
        assert_eq!(ber_sint(&[0xFF, 0x7F]), -129);
        assert!(parse_oid("1.3.6.1").is_some() && parse_oid("3.1").is_none() && parse_oid("1.x").is_none() && parse_oid("1").is_none());
    }

    #[test]
    fn a_v2c_trap_carries_the_event() {
        let (d, _) = with_community(|| datagram(&cfg("x"), &ev(), Duration::from_secs(1_800_000_000), 4242).unwrap());
        let (t, msg, rest) = ber_read(&d).unwrap();
        assert!(t == 0x30 && rest.is_empty());
        let (_, v, r) = ber_read(msg).unwrap();
        assert_eq!(v, [1], "SNMPv2c is version 1 on the wire");
        let (_, c, r) = ber_read(r).unwrap();
        assert_eq!(c, b"ops-ro");
        let (tag, pdu, _) = ber_read(r).unwrap();
        assert_eq!(tag, TAG_TRAP);
        let b = decode_binds(pdu);
        assert_eq!((b[0].0.as_str(), b[0].1, b[0].2.as_slice()), ("1.3.6.1.2.1.1.3.0", 0x43, &[0x10u8, 0x92][..]));
        assert_eq!((b[1].0.as_str(), b[1].1), ("1.3.6.1.6.3.1.1.4.1.0", 0x06));
        assert_eq!(b[1].2, encode_oid(&[1, 3, 6, 1, 4, 1, 32473, 1, 0, 1])[2..]);
        let text = |n: usize| String::from_utf8(b[n].2.clone()).unwrap();
        assert_eq!(b[2].0, "1.3.6.1.4.1.32473.1.1.1.0");
        assert_eq!((text(2), text(3), text(5), text(6), text(7), text(8), text(9), text(11)), ("pkgm".into(), "pkgm.pack.failed".into(), "pack p1 failed".into(), "target full".into(), "h1".into(), "2026-10-31T10:00:00Z".into(), ev().dedup_key(), "package=p1".into()));
        assert_eq!(b[4].2, [3], "error is severity 3");
        assert_eq!(b.len(), 12);
    }

    #[test]
    fn a_resolution_is_the_second_notification_and_the_subtree_is_settable() {
        let mut s = cfg("x");
        s.enterprise_oid = Some("1.3.6.1.4.1.99999.7".into());
        let mut e = ev();
        e.action = Action::Resolve;
        let (d, _) = with_community(|| datagram(&s, &e, Duration::from_secs(1_800_000_000), 0).unwrap());
        let (_, msg, _) = ber_read(&d).unwrap();
        let (_, _, r) = ber_read(msg).unwrap();
        let (_, _, r) = ber_read(r).unwrap();
        let (_, pdu, _) = ber_read(r).unwrap();
        let b = decode_binds(pdu);
        assert_eq!(b[1].2, encode_oid(&[1, 3, 6, 1, 4, 1, 99999, 7, 0, 2])[2..]);
        assert_eq!(b[2].0, "1.3.6.1.4.1.99999.7.1.1.0");
    }

    #[test]
    fn a_trap_is_sent_once_and_an_inform_waits_for_its_response() {
        let u = UdpSocket::bind("127.0.0.1:0").unwrap();
        u.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let a = u.local_addr().unwrap().to_string();
        let got = with_community(|| send(&cfg(&a), &ev()).unwrap());
        assert!(got.starts_with("snmp v2c trap, "), "{got}");
        let mut b = [0u8; 4096];
        let n = u.recv(&mut b).unwrap();
        assert!(ber_read(&b[..n]).is_some_and(|(t, _, r)| t == 0x30 && r.is_empty()));
        // an inform: the station answers the second attempt only
        let mut s = cfg(&a);
        s.inform = true;
        let h = std::thread::spawn(move || {
            let mut b = [0u8; 4096];
            let (_, _) = u.recv_from(&mut b).unwrap();
            let (n, from) = u.recv_from(&mut b).unwrap();
            let (_, msg, _) = ber_read(&b[..n]).unwrap();
            let (_, _, r) = ber_read(msg).unwrap();
            let (_, _, r) = ber_read(r).unwrap();
            let (tag, pdu, _) = ber_read(r).unwrap();
            assert_eq!(tag, TAG_INFORM);
            let (_, rid, _) = ber_read(pdu).unwrap();
            let resp = v2c_message("ops-ro", ber_tlv(TAG_RESPONSE, &[ber_int(ber_sint(rid)), ber_int(0), ber_int(0), ber_seq(&[])].concat()));
            u.send_to(&resp, from).unwrap();
        });
        let got = with_community(|| send(&s, &ev()).unwrap());
        h.join().unwrap();
        assert!(got.ends_with("acknowledged"), "{got}");
        // nobody answers: refused with the count of attempts
        let silent = UdpSocket::bind("127.0.0.1:0").unwrap();
        s.address = silent.local_addr().unwrap().to_string();
        s.timeout_secs = Some(1);
        s.retries = Some(0);
        let e = with_community(|| send(&s, &ev()).unwrap_err());
        assert!(e.contains("no response in 1 attempt"), "{e}");
    }

    #[test]
    fn the_localized_key_is_rfc_3414s() {
        // RFC 3414 A.3.2: password "maplesyrup", engine id 00 00 00 00 00 00 00 00 00 00 00 02
        let k = localized_key(SnmpAuth::Sha1, b"maplesyrup", &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2]);
        assert_eq!(k, [0x66, 0x95, 0xfe, 0xbc, 0x92, 0x88, 0xe3, 0x62, 0x82, 0x23, 0x5f, 0xc7, 0x15, 0x1f, 0x12, 0x84, 0x97, 0xb3, 0x8f, 0x3f]);
    }

    fn v3(extra: &str) -> Snmp {
        std::env::set_var("NTFR_TEST_SNMP_AUTH", "auth-pass-1");
        std::env::set_var("NTFR_TEST_SNMP_PRIV", "priv-pass-1");
        match crate::Config::parse(&format!("[channel.n]\nkind = \"snmp\"\naddress = \"nms:162\"\nversion = \"3\"\nuser = \"ao\"\nauth_password = \"env:NTFR_TEST_SNMP_AUTH\"\n{extra}")).unwrap().channel.get("n") {
            Some(crate::channels::Channel::Snmp(s)) => s.clone(),
            _ => panic!("not an snmp channel"),
        }
    }

    /// The parts of a v3 message: `(flags, engine id, boots, time, user, mac, salt, data, offset of the mac)`.
    #[allow(clippy::type_complexity)]
    fn v3_parts(d: &[u8]) -> (u8, Vec<u8>, i64, i64, Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>, usize) {
        let (_, msg, _) = ber_read(d).unwrap();
        let (_, v, r) = ber_read(msg).unwrap();
        assert_eq!(v, [3]);
        let (_, head, r) = ber_read(r).unwrap();
        let (_, _id, h) = ber_read(head).unwrap();
        let (_, _max, h) = ber_read(h).unwrap();
        let (_, flags, h) = ber_read(h).unwrap();
        let (_, model, _) = ber_read(h).unwrap();
        assert_eq!(model, [3], "the user-based security model");
        let (_, sec, data) = ber_read(r).unwrap();
        let (_, sec, _) = ber_read(sec).unwrap();
        let (_, engine, s) = ber_read(sec).unwrap();
        let (_, boots, s) = ber_read(s).unwrap();
        let (_, time, s) = ber_read(s).unwrap();
        let (_, user, s) = ber_read(s).unwrap();
        let (_, mac, s) = ber_read(s).unwrap();
        let (_, salt, _) = ber_read(s).unwrap();
        let at = mac.as_ptr() as usize - d.as_ptr() as usize;
        (flags[0], engine.to_vec(), ber_sint(boots), ber_sint(time), user.to_vec(), mac.to_vec(), salt.to_vec(), data.to_vec(), at)
    }

    #[test]
    fn a_v3_trap_is_authenticated_by_this_engine() {
        for (proto, auth, len) in [("sha1", SnmpAuth::Sha1, 12), ("sha256", SnmpAuth::Sha256, 24), ("sha512", SnmpAuth::Sha512, 48)] {
            let s = v3(&format!("auth_protocol = \"{proto}\"\n"));
            assert!(problems(&s).is_empty(), "{:?}", problems(&s));
            let now = Duration::from_secs(ENGINE_EPOCH + 1000);
            let (d, _) = datagram(&s, &ev(), now, 1).unwrap();
            let (flags, engine, boots, time, user, mac, salt, data, at) = v3_parts(&d);
            assert_eq!(flags, 0x01, "authNoPriv, not reportable");
            assert_eq!(engine, [&[0x80, 0x00, 0x7E, 0xD9, 4][..], b"h1"].concat());
            assert_eq!((boots, time, user.as_slice()), (1, 1000, &b"ao"[..]));
            assert!(mac.len() == len && salt.is_empty());
            // the code is the HMAC over the message with the code zeroed
            let mut z = d.clone();
            z[at..at + len].fill(0);
            let key = aws_lc_rs::hmac::Key::new(auth.hmac(), &localized_key(auth, b"auth-pass-1", &engine));
            assert_eq!(aws_lc_rs::hmac::sign(&key, &z).as_ref()[..len], mac[..]);
            // the scoped PDU is in the clear: the context engine and the trap
            let (_, scoped, _) = ber_read(&data).unwrap();
            let (_, ctx, r) = ber_read(scoped).unwrap();
            assert_eq!(ctx, engine);
            let (_, _name, r) = ber_read(r).unwrap();
            assert_eq!(ber_read(r).unwrap().0, TAG_TRAP);
        }
    }

    #[test]
    fn a_v3_trap_with_privacy_is_aes_128_cfb() {
        let s = v3("auth_protocol = \"sha256\"\npriv_password = \"env:NTFR_TEST_SNMP_PRIV\"\nengine_id = \"80:00:7e:d9:05:01:02:03\"\n");
        let now = Duration::from_secs(ENGINE_EPOCH + 77);
        let (d, _) = datagram(&s, &ev(), now, 1).unwrap();
        let (flags, engine, boots, time, _, _, salt, data, _) = v3_parts(&d);
        assert_eq!(flags, 0x03, "authPriv");
        assert_eq!(engine, [0x80, 0, 0x7e, 0xd9, 5, 1, 2, 3]);
        assert_eq!(salt.len(), 8);
        let (t, cipher, _) = ber_read(&data).unwrap();
        assert_eq!(t, 0x04, "the encrypted scoped PDU is an octet string");
        use aws_lc_rs::cipher::{DecryptingKey, DecryptionContext, UnboundCipherKey, AES_128};
        let k = localized_key(SnmpAuth::Sha256, b"priv-pass-1", &engine);
        let mut iv = [0u8; 16];
        iv[..4].copy_from_slice(&(boots as u32).to_be_bytes());
        iv[4..8].copy_from_slice(&(time as u32).to_be_bytes());
        iv[8..].copy_from_slice(&salt);
        let key = DecryptingKey::cfb128(UnboundCipherKey::new(&AES_128, &k[..16]).unwrap()).unwrap();
        let mut buf = cipher.to_vec();
        let plain = key.decrypt(&mut buf, DecryptionContext::Iv128(iv.into())).unwrap();
        let (t, scoped, _) = ber_read(plain).unwrap();
        assert_eq!(t, 0x30);
        let (_, ctx, _) = ber_read(scoped).unwrap();
        assert_eq!(ctx, engine);
    }

    #[test]
    fn what_is_missing_is_said_with_its_key() {
        // a configuration with a problem is refused when it is read
        let p = |t: &str| crate::Config::parse(&format!("[channel.n]\nkind = \"snmp\"\n{t}")).map(|_| String::new()).unwrap_or_else(|e| e);
        assert!(p("address = \"\"\ncommunity = \"env:C\"\n").contains("`address`"));
        assert!(p("address = \"h\"\n").contains("`community` is missing"));
        assert!(p("address = \"h\"\ncommunity = \"public\"\n").contains("community is a secret"));
        assert!(p("address = \"h\"\nversion = \"3\"\n").contains("`user`"));
        assert!(p("address = \"h\"\nversion = \"3\"\nuser = \"u\"\nauth_password = \"env:A\"\ninform = true\n").contains("not built"));
        assert!(p("address = \"h\"\nversion = \"3\"\nuser = \"u\"\nauth_password = \"plain-secret\"\n").contains("auth_password is a secret"));
        assert!(p("address = \"h\"\ncommunity = \"env:C\"\nenterprise_oid = \"1.3.6\"\n").contains("enterprise_oid"));
        assert!(p("address = \"h\"\nversion = \"3\"\nuser = \"u\"\nauth_password = \"env:A\"\nengine_id = \"zz\"\n").contains("engine_id"));
        assert_eq!(p("address = \"h\"\ncommunity = \"env:C\"\ninform = true\n"), "");
        assert_eq!(split_address("nms"), ("nms".into(), 162));
        assert_eq!(split_address("[::1]:1162"), ("::1".into(), 1162));
    }
}
