//! The HTTP transport every web destination shares: one request with
//! RETRIES (with a growing pause; `Retry-After` up to 5 s is honoured) where
//! the far end has NOT taken it: no connection, 408, 429, 500, 503. Where
//! nobody can say whether it has (no answer in time, the connection broke,
//! 502, 504) only a request that may arrive twice is tried again: one that
//! reads, or one the far end knows by a key. And the small
//! primitives the destinations sign with (HMAC-SHA256, SHA-256, hex,
//! base64, percent-encoding).

use std::time::Duration;

use serde_json::Value;

/// Retries when a channel says nothing (`retries = N` overrides).
pub const RETRIES: u32 = 2;

/// One HTTP request.
pub struct Req<'a> {
    pub method: &'a str,
    pub url: &'a str,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub content_type: &'a str,
    pub timeout: Duration,
    pub retries: u32,
    /// the far end knows the request by a key it carries: a second one
    /// changes nothing there
    pub keyed: bool,
}

/// What came back on a 2xx.
pub struct Answer {
    pub status: u16,
    pub body: String,
}

impl<'a> Req<'a> {
    pub fn json(method: &'a str, url: &'a str, body: &Value) -> Self {
        Req { method, url, headers: Vec::new(), body: body.to_string().into_bytes(), content_type: "application/json", timeout: super::channels::TIMEOUT, retries: RETRIES, keyed: false }
    }
    pub fn form(url: &'a str, pairs: &[(&str, &str)]) -> Self {
        let body = pairs.iter().map(|(k, v)| format!("{}={}", pct(k), pct(v))).collect::<Vec<_>>().join("&");
        Req { method: "POST", url, headers: Vec::new(), body: body.into_bytes(), content_type: "application/x-www-form-urlencoded", timeout: super::channels::TIMEOUT, retries: RETRIES, keyed: false }
    }
    pub fn header(mut self, k: &str, v: &str) -> Self {
        self.headers.push((k.to_string(), v.to_string()));
        self
    }
    pub fn basic(self, user: &str, pass: &str) -> Self {
        let v = format!("Basic {}", b64(format!("{user}:{pass}").as_bytes()));
        self.header("Authorization", &v)
    }
    pub fn limits(mut self, timeout: Duration, retries: Option<u32>) -> Self {
        self.timeout = timeout;
        self.retries = retries.unwrap_or(RETRIES);
        self
    }

    /// The far end knows this request by a key (a dedup key, an alias).
    pub fn keyed(mut self) -> Self {
        self.keyed = true;
        self
    }

    /// May it arrive twice?
    fn twice(&self) -> bool {
        self.keyed || matches!(self.method, "GET" | "HEAD" | "PUT" | "DELETE") || self.headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("Idempotency-Key"))
    }

    /// Send it; `Err` names the status (and the far end's short answer) or
    /// the transport error of the last try.
    pub fn send(&self) -> Result<Answer, String> {
        // only what reads follows a redirect: a message that does would
        // arrive as a GET without its body and count as delivered
        let agent = agent_with(self.timeout, if self.method == "GET" { 10 } else { 0 });
        let mut last = String::new();
        let mut tries = 0;
        for attempt in 0..=self.retries {
            let mut req = ureq::http::Request::builder().method(self.method).uri(self.url).header("Content-Type", self.content_type);
            for (k, v) in &self.headers {
                req = req.header(k, v);
            }
            tries = attempt + 1;
            let r = if self.body.is_empty() && self.method == "GET" {
                agent.run(req.body(()).map_err(|e| e.to_string())?)
            } else {
                agent.run(req.body(self.body.clone()).map_err(|e| e.to_string())?)
            };
            let pause = match r {
                Ok(resp) if (300..400).contains(&resp.status().as_u16()) => {
                    return Err(format!("http {}: the address has moved, nothing was delivered (name the new one in the channel)", resp.status().as_u16()));
                }
                Ok(mut resp) if resp.status().as_u16() < 400 => {
                    let status = resp.status().as_u16();
                    let body = resp.body_mut().read_to_string().unwrap_or_default();
                    return Ok(Answer { status, body });
                }
                Ok(mut resp) => {
                    let code = resp.status().as_u16();
                    let after = resp.headers().get("Retry-After").and_then(|v| v.to_str().ok()).and_then(|s| s.trim().parse::<u64>().ok());
                    let said = resp.body_mut().read_to_string().unwrap_or_default();
                    let said = said.trim();
                    last = if said.is_empty() { format!("http {code}") } else { format!("http {code}: {}", short(said)) };
                    if !(code == 408 || code == 429 || code >= 500) {
                        return Err(last);
                    }
                    if matches!(code, 502 | 504) && !self.twice() {
                        return Err(format!("{last} ({MAYBE})"));
                    }
                    after.map(|s| Duration::from_secs(s.min(5)))
                }
                Err(e) => {
                    last = e.to_string();
                    if !before_it_was_sent(&e) && !self.twice() {
                        return Err(format!("{last} ({MAYBE})"));
                    }
                    None
                }
            };
            if attempt < self.retries {
                std::thread::sleep(pause.unwrap_or(Duration::from_millis(200 * (1 << attempt))));
            }
        }
        Err(if tries > 1 { format!("{last} (after {tries} tries)") } else { last })
    }
}

/// What a delivery says that was not tried again.
const MAYBE: &str = "it may have arrived, not sent again";

/// Did the request fail before a byte of it left?
fn before_it_was_sent(e: &ureq::Error) -> bool {
    use std::io::ErrorKind::*;
    match e {
        ureq::Error::ConnectionFailed | ureq::Error::HostNotFound | ureq::Error::BadUri(_) | ureq::Error::Tls(_) | ureq::Error::Rustls(_) | ureq::Error::ConnectProxyFailed(_) => true,
        ureq::Error::Timeout(t) => matches!(t, ureq::Timeout::Resolve | ureq::Timeout::Connect),
        ureq::Error::Io(e) => matches!(e.kind(), ConnectionRefused | HostUnreachable | NetworkUnreachable | AddrNotAvailable),
        _ => false,
    }
}

/// The HTTP agent: TLS on the AO provider (`fndn_tls`: aws-lc-rs, hybrid
/// post-quantum key exchange X25519MLKEM768 first) with the webpki roots;
/// an HTTP error status comes back as a response, the caller decides.
pub fn agent(timeout: Duration) -> ureq::Agent {
    agent_with(timeout, 10)
}

fn agent_with(timeout: Duration, redirects: u32) -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::Rustls)
        .unversioned_rustls_crypto_provider(fndn_tls::provider())
        .build();
    ureq::Agent::config_builder().timeout_global(Some(timeout)).max_redirects(redirects).http_status_as_error(false).tls_config(tls).build().new_agent()
}

fn short(s: &str) -> String {
    let one: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() > 200 {
        format!("{}…", one.chars().take(200).collect::<String>())
    } else {
        one
    }
}

/// POST a JSON body; a 2xx answer is a delivery (`http <status>`).
pub fn post_json(url: &str, headers: &[(String, String)], body: &Value, t: Duration) -> Result<String, String> {
    let mut r = Req::json("POST", url, body).limits(t, None);
    r.headers.extend(headers.iter().cloned());
    r.send().map(|a| format!("http {}", a.status))
}

// ── primitives ─────────────────────────────────────────────────────────

pub fn hmac_sha256(key: &[u8], data: &[u8]) -> Vec<u8> {
    let k = aws_lc_rs::hmac::Key::new(aws_lc_rs::hmac::HMAC_SHA256, key);
    aws_lc_rs::hmac::sign(&k, data).as_ref().to_vec()
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn b64(data: &[u8]) -> String {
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

/// RFC 3986 percent-encoding: everything but the unreserved characters
/// (what AWS SigV4 and a URL path segment both want).
pub fn pct(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            o.push(b as char);
        } else {
            o.push_str(&format!("%{b:02X}"));
        }
    }
    o
}

/// `base` + `/` + `path`, one slash between.
pub fn join(base: &str, path: &str) -> String {
    format!("{}/{}", base.trim_end_matches('/'), path.trim_start_matches('/'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::Mock;

    #[test]
    fn a_5xx_is_tried_again_and_a_4xx_is_not() {
        let m = Mock::start(vec![(503, "busy".into()), (200, "ok".into())]);
        let r = Req::json("POST", &m.url("/x"), &serde_json::json!({"a": 1})).limits(Duration::from_secs(5), Some(2)).send().unwrap();
        assert_eq!(r.status, 200);
        assert_eq!(m.requests().len(), 2);
        let m = Mock::start(vec![(400, "bad field".into()), (200, "ok".into())]);
        let e = Req::json("POST", &m.url("/x"), &serde_json::json!({})).limits(Duration::from_secs(5), Some(2)).send().err().unwrap();
        assert_eq!(e, "http 400: bad field");
        assert_eq!(m.requests().len(), 1);
        let m = Mock::start(vec![(500, String::new()), (500, String::new())]);
        let e = Req::json("POST", &m.url("/x"), &serde_json::json!({})).limits(Duration::from_secs(5), Some(1)).send().err().unwrap();
        assert_eq!(e, "http 500 (after 2 tries)");
    }

    /// A far end that reads the request and then says nothing.
    fn silent() -> (String, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
        use std::io::Read;
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/x", l.local_addr().unwrap());
        let n = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let k = n.clone();
        std::thread::spawn(move || {
            for s in l.incoming().flatten() {
                let mut s = s;
                let _ = s.read(&mut [0u8; 4096]);
                k.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                drop(s);
            }
        });
        (url, n)
    }

    /// The far end had the message when the connection broke: it is not sent
    /// a second time, unless the far end knows it by a key.
    #[test]
    fn a_message_that_may_have_arrived_is_not_sent_again() {
        use std::sync::atomic::Ordering::SeqCst;
        let t = Duration::from_secs(5);
        let (url, n) = silent();
        let e = Req::json("POST", &url, &serde_json::json!({})).limits(t, Some(2)).send().err().unwrap();
        assert!(e.ends_with("(it may have arrived, not sent again)"), "{e}");
        assert_eq!(n.load(SeqCst), 1);
        Req::json("POST", &url, &serde_json::json!({})).limits(t, Some(2)).keyed().send().err().unwrap();
        assert_eq!(n.load(SeqCst), 4, "three tries under a key");
        Req::json("POST", &url, &serde_json::json!({})).limits(t, Some(1)).header("Idempotency-Key", "m1").send().err().unwrap();
        assert_eq!(n.load(SeqCst), 6);
        // a gateway that lost its answer does not know either
        let m = Mock::start(vec![(504, String::new()), (200, "ok".into())]);
        let e = Req::json("POST", &m.url("/x"), &serde_json::json!({})).limits(t, Some(2)).send().err().unwrap();
        assert_eq!(e, "http 504 (it may have arrived, not sent again)");
        assert_eq!(m.requests().len(), 1);
        // nobody listens: nothing can have arrived, every try is made
        let e = Req::json("POST", "http://127.0.0.1:1/x", &serde_json::json!({})).limits(t, Some(1)).send().err().unwrap();
        assert!(e.ends_with("(after 2 tries)"), "{e}");
    }

    /// A moved address answers a GET with a page: the message is not there.
    #[test]
    fn a_moved_address_is_no_delivery() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        std::thread::spawn(move || {
            use std::io::{Read, Write};
            for (i, s) in l.incoming().flatten().enumerate() {
                let mut s = s;
                let _ = s.read(&mut [0u8; 4096]);
                let head = if i == 0 { format!("HTTP/1.1 302 Found\r\nLocation: http://{addr}/login\r\n") } else { "HTTP/1.1 200 OK\r\n".to_string() };
                let _ = s.write_all(format!("{head}Content-Length: 0\r\nConnection: close\r\n\r\n").as_bytes());
            }
        });
        let e = Req::json("POST", &format!("http://{addr}/hook"), &serde_json::json!({"a": 1})).limits(Duration::from_secs(5), Some(2)).send().err().unwrap();
        assert!(e.starts_with("http 302: the address has moved"), "{e}");
    }

    #[test]
    fn primitives() {
        // RFC 4231 test case 2
        assert_eq!(hex(&hmac_sha256(b"Jefe", b"what do ya want for nothing?")), "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843");
        assert_eq!(b64(b"user:pass"), "dXNlcjpwYXNz");
        assert_eq!(pct("a b/c=+!"), "a%20b%2Fc%3D%2B%21");
        assert_eq!(join("http://h/", "/v2/x"), "http://h/v2/x");
    }
}
