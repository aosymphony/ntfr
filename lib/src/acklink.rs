//! ACKNOWLEDGE FROM THE PHONE: a signed, short-lived link in the message.
//!
//! ```toml
//! [acklink]
//! base_url = "https://ao.example.net/ntfr/ack"   # where the link points
//! key = "file:$AO_HOME/config/ntfr/ack.key"       # a REFERENCE: the signing key
//! ttl = "4h"                                      # how long a link works (default 4h)
//! ```
//!
//! With `[acklink]`, a trigger that opens a notice under an escalation
//! policy carries the field `acknowledge` = `<base_url>?t=<token>`: the
//! mail, chat and SMS show it, an ntfy message gets an *Acknowledge*
//! button. The token is `<payload>.<signature>` (base64url): the payload
//! names the dedup key, the person on duty told and the end of its life;
//! the signature is HMAC-SHA256 with the key. A token whose signature does
//! not match, or whose time is over, acknowledges nothing.
//!
//! WHO ANSWERS THE LINK: `aoex ntfr acknowledge link --token T` (the
//! notifier's side, for any front door), and the listener `aoex ntfr serve`
//! (`GET` shows a confirmation page, its `POST` acknowledges — a link
//! preview never acknowledges). Answering it in the GUI daemon is the GUI's
//! work.

use serde::{Deserialize, Serialize};

use crate::routes::duration_secs;

/// `[acklink]` of the central file.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AckLink {
    pub base_url: String,
    /// a REFERENCE to the signing key (at least 32 bytes)
    pub key: String,
    #[serde(default)]
    pub ttl: Option<String>,
}

/// What a token says.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Claim {
    /// the dedup key
    pub k: String,
    /// the person told (empty = none named)
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub p: String,
    /// unix seconds: its end
    pub exp: i64,
}

const TTL: &str = "4h";

impl AckLink {
    pub fn ttl_secs(&self) -> Result<i64, String> {
        duration_secs(self.ttl.as_deref().unwrap_or(TTL)).map_err(|e| e.replace("throttle", "ttl"))
    }
    pub fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        if !crate::is_reference(&self.key) {
            out.push("key is a secret — give it by reference (env:, file:, vault:, credential:, safe://)".into());
        }
        if !(self.base_url.starts_with("https://") || self.base_url.starts_with("http://127.0.0.1") || self.base_url.starts_with("http://localhost")) {
            out.push(format!("base_url `{}`: https (plain http only on the loopback)", self.base_url));
        }
        if let Err(e) = self.ttl_secs() {
            out.push(e);
        }
        out
    }
    fn secret(&self) -> Result<Vec<u8>, String> {
        let k = crate::resolve(&self.key)?;
        if k.len() < 32 {
            return Err("the acknowledge link's key is shorter than 32 bytes".into());
        }
        Ok(k.into_bytes())
    }

    /// A token for `dedup_key`, told to `person`, from `now`.
    pub fn token(&self, dedup_key: &str, person: Option<&str>, now: i64) -> Result<String, String> {
        let c = Claim { k: dedup_key.into(), p: person.unwrap_or_default().into(), exp: now + self.ttl_secs()? };
        let payload = b64(&serde_json::to_vec(&c).map_err(|e| e.to_string())?);
        let sig = b64(&crate::http::hmac_sha256(&self.secret()?, payload.as_bytes()));
        Ok(format!("{payload}.{sig}"))
    }

    /// The link of a token.
    pub fn url(&self, token: &str) -> String {
        format!("{}{}t={token}", self.base_url, if self.base_url.contains('?') { "&" } else { "?" })
    }

    /// What a token says, when its signature holds and its time is not over.
    pub fn verify(&self, token: &str, now: i64) -> Result<Claim, String> {
        let (payload, sig) = token.trim().split_once('.').ok_or("not an acknowledge token")?;
        let want = crate::http::hmac_sha256(&self.secret()?, payload.as_bytes());
        let got = unb64(sig).ok_or("not an acknowledge token")?;
        if got.len() != want.len() || got.iter().zip(&want).fold(0u8, |a, (x, y)| a | (x ^ y)) != 0 {
            return Err("the token's signature does not hold".into());
        }
        let c: Claim = serde_json::from_slice(&unb64(payload).ok_or("not an acknowledge token")?).map_err(|_| "not an acknowledge token")?;
        if now >= c.exp {
            return Err("the link's time is over".into());
        }
        Ok(c)
    }
}

/// `ev` with its acknowledge link (the field `acknowledge`), when the
/// configuration has `[acklink]`; a link that cannot be made is left out
/// (said on stderr: the message still goes).
pub fn stamp(cfg: &crate::Config, ev: &crate::Event, person: Option<&str>, now: i64) -> crate::Event {
    let Some(a) = &cfg.acklink else { return ev.clone() };
    if ev.action != crate::Action::Trigger {
        return ev.clone();
    }
    match a.token(&ev.dedup_key(), person, now) {
        Ok(t) => ev.clone().field("acknowledge", &a.url(&t)),
        Err(e) => {
            eprintln!("no acknowledge link: {e}");
            ev.clone()
        }
    }
}

const ALPHA: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// base64url without padding.
pub fn b64(data: &[u8]) -> String {
    let mut out = String::new();
    for ch in data.chunks(3) {
        let n = (ch[0] as u32) << 16 | (*ch.get(1).unwrap_or(&0) as u32) << 8 | *ch.get(2).unwrap_or(&0) as u32;
        for i in 0..=ch.len() {
            out.push(ALPHA[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

/// base64url without padding, back.
pub fn unb64(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in s.bytes() {
        let v = ALPHA.iter().position(|a| *a == c)? as u32;
        acc = acc << 6 | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits & 0xff) as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link() -> AckLink {
        std::env::set_var("AO_ACKLINK_TEST_KEY", "0123456789abcdef0123456789abcdef");
        toml::from_str("base_url = \"https://ao.example.net/ntfr/ack\"\nkey = \"env:AO_ACKLINK_TEST_KEY\"\nttl = \"1h\"\n").unwrap()
    }

    // tests: acknowledge link
    #[test]
    fn a_token_holds_for_its_time_and_a_changed_one_never() {
        let l = link();
        let t = l.token("moni.problem:disk/h1", Some("alice"), 1000).unwrap();
        assert_eq!(l.verify(&t, 1000 + 3599).unwrap(), Claim { k: "moni.problem:disk/h1".into(), p: "alice".into(), exp: 4600 });
        assert!(l.verify(&t, 4600).unwrap_err().contains("time is over"));
        // another key in the payload, the same signature
        let (_, sig) = t.split_once('.').unwrap();
        let forged = format!("{}.{sig}", b64(br#"{"k":"moni.problem:x/y","exp":99999}"#));
        assert!(l.verify(&forged, 1000).unwrap_err().contains("signature"));
        assert!(l.verify("nonsense", 1000).is_err());
        assert!(l.url(&t).starts_with("https://ao.example.net/ntfr/ack?t="));
        for n in 0..10 {
            let d: Vec<u8> = (0..n).collect();
            assert_eq!(unb64(&b64(&d)).unwrap(), d);
        }
    }

    // tests: acknowledge link
    #[test]
    fn a_plain_key_a_short_key_and_plain_http_are_refused() {
        let bad: AckLink = toml::from_str("base_url = \"http://ao.example.net/ack\"\nkey = \"hunter2\"\n").unwrap();
        let p = bad.problems().join("; ");
        assert!(p.contains("by reference") && p.contains("https"), "{p}");
        std::env::set_var("AO_ACKLINK_SHORT", "short");
        let short: AckLink = toml::from_str("base_url = \"https://a/ack\"\nkey = \"env:AO_ACKLINK_SHORT\"\n").unwrap();
        assert!(short.token("k", None, 0).unwrap_err().contains("32 bytes"));
    }
}
