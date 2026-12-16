//! THE PEOPLE A ROUTE MAILS (`to`): an account's address, read from the
//! account plane at the moment of sending. Never printed, never kept.

use serde_json::Value;
use usrl_lib::identity::ProviderKind;

/// The account's mail address in the realm the global accounts live in.
/// `Ok(None)`: no realm, no such account, a disabled one, or one without an address.
/// `Err`: the realm could not be asked now.
pub fn address_of(account: &str) -> Result<Option<String>, String> {
    let auth = usrl_lib::Auth::new();
    if !auth.identity_file()?.providers.iter().any(|p| matches!(p.kind, ProviderKind::Keycloak(_))) {
        return Ok(None);
    }
    let (api, _) = auth.directory_admin(None)?;
    let a = api.call("GET", &format!("users?username={}&exact=true&briefRepresentation=false", pct(account)), None)?;
    if !(200..300).contains(&a.status) {
        return Err(format!("the realm answered {}", a.status));
    }
    Ok(a.body.as_ref().and_then(|b| pick(b, account)))
}

/// The address of the enabled user named exactly `account`.
fn pick(users: &Value, account: &str) -> Option<String> {
    let u = users.as_array()?.iter().find(|u| u["username"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(account)))?;
    if u["enabled"].as_bool() == Some(false) {
        return None;
    }
    u["email"].as_str().filter(|e| e.contains('@') && !e.contains(['\r', '\n', '<', '>', ' '])).map(str::to_string)
}

fn pct(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // tests: send
    #[test]
    fn only_the_exact_enabled_account_gives_an_address() {
        let v = json!([
            {"username": "annabel", "email": "annabel@example.org", "enabled": true},
            {"username": "Anna", "email": "anna@example.org", "enabled": true},
            {"username": "gone", "email": "gone@example.org", "enabled": false},
            {"username": "odd", "email": "a@example.org\r\nRCPT TO:<b@example.org>", "enabled": true},
            {"username": "bare", "enabled": true},
        ]);
        assert_eq!(pick(&v, "anna").as_deref(), Some("anna@example.org"));
        for a in ["gone", "odd", "bare", "nobody"] {
            assert_eq!(pick(&v, a), None, "{a}");
        }
        assert_eq!(pct("a b&c"), "a%20b%26c");
    }
}
