//! The HTTP transport every web destination shares: one request with
//! RETRIES (a connection error, 408, 429 or a 5xx is tried again, with a
//! growing pause; `Retry-After` up to 5 s is honoured), and the small
//! primitives the destinations sign with (HMAC-SHA256, SHA-256, hex,
//! base64, percent-encoding).

use std::time::Duration;

use serde_json::Value;

/// Retries when a channel says nothing (`retries = N` overrides).
pub const RETRIES: u32 = 2;

/// One HTTP request.
pub(crate) struct Req<'a> {
    pub method: &'a str,
    pub url: &'a str,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub content_type: &'a str,
    pub timeout: Duration,
    pub retries: u32,
}

/// What came back on a 2xx.
pub(crate) struct Answer {
    pub status: u16,
    pub body: String,
}

impl<'a> Req<'a> {
    pub fn json(method: &'a str, url: &'a str, body: &Value) -> Self {
        Req { method, url, headers: Vec::new(), body: body.to_string().into_bytes(), content_type: "application/json", timeout: super::channels::TIMEOUT, retries: RETRIES }
    }
    pub fn form(url: &'a str, pairs: &[(&str, &str)]) -> Self {
        let body = pairs.iter().map(|(k, v)| format!("{}={}", pct(k), pct(v))).collect::<Vec<_>>().join("&");
        Req { method: "POST", url, headers: Vec::new(), body: body.into_bytes(), content_type: "application/x-www-form-urlencoded", timeout: super::channels::TIMEOUT, retries: RETRIES }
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

    /// Send it; `Err` names the status (and the far end's short answer) or
    /// the transport error of the last try.
    pub fn send(&self) -> Result<Answer, String> {
        let agent = agent(self.timeout);
        let mut last = String::new();
        for attempt in 0..=self.retries {
            let mut req = ureq::http::Request::builder().method(self.method).uri(self.url).header("Content-Type", self.content_type);
            for (k, v) in &self.headers {
                req = req.header(k, v);
            }
            let r = if self.body.is_empty() && self.method == "GET" {
                req.body(()).map_err(|e| e.to_string()).and_then(|q| agent.run(q).map_err(|e| e.to_string()))
            } else {
                req.body(self.body.clone()).map_err(|e| e.to_string()).and_then(|q| agent.run(q).map_err(|e| e.to_string()))
            };
            let pause = match r {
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
                    after.map(|s| Duration::from_secs(s.min(5)))
                }
                Err(e) => {
                    last = e;
                    None
                }
            };
            if attempt < self.retries {
                std::thread::sleep(pause.unwrap_or(Duration::from_millis(200 * (1 << attempt))));
            }
        }
        Err(if self.retries > 0 { format!("{last} (after {} tries)", self.retries + 1) } else { last })
    }
}

/// The HTTP agent: TLS on the AO provider (`fndn_tls`: aws-lc-rs, hybrid
/// post-quantum key exchange X25519MLKEM768 first) with the webpki roots;
/// an HTTP error status comes back as a response, the caller decides.
pub(crate) fn agent(timeout: Duration) -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::Rustls)
        .unversioned_rustls_crypto_provider(fndn_tls::provider())
        .build();
    ureq::Agent::config_builder().timeout_global(Some(timeout)).http_status_as_error(false).tls_config(tls).build().new_agent()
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

pub(crate) fn hmac_sha256(key: &[u8], data: &[u8]) -> Vec<u8> {
    let k = aws_lc_rs::hmac::Key::new(aws_lc_rs::hmac::HMAC_SHA256, key);
    aws_lc_rs::hmac::sign(&k, data).as_ref().to_vec()
}

pub(crate) fn sha256(data: &[u8]) -> Vec<u8> {
    aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, data).as_ref().to_vec()
}

pub(crate) fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub(crate) fn b64(data: &[u8]) -> String {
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
pub(crate) fn pct(s: &str) -> String {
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
pub(crate) fn join(base: &str, path: &str) -> String {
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

    #[test]
    fn primitives() {
        // RFC 4231 test case 2
        assert_eq!(hex(&hmac_sha256(b"Jefe", b"what do ya want for nothing?")), "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843");
        assert_eq!(hex(&sha256(b"")), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(b64(b"user:pass"), "dXNlcjpwYXNz");
        assert_eq!(pct("a b/c=+!"), "a%20b%2Fc%3D%2B%21");
        assert_eq!(join("http://h/", "/v2/x"), "http://h/v2/x");
    }
}
