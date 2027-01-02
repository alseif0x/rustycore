//! SRP REST session helpers.
//!
//! Separated from handlers.rs under #693.

use super::*;

pub(super) const SRP_SESSION_COOKIE_NAME: &str = "JSESSIONID";

pub(super) fn make_srp_session_token() -> String {
    let mut bytes = [0u8; 20];
    rand::thread_rng().fill(&mut bytes);
    hex_encode(&bytes)
}

pub(super) fn srp_challenge_headers_with_cookie(token: &str) -> Vec<(&'static str, String)> {
    vec![
        ("Content-Type", "application/json;charset=utf-8".to_string()),
        (
            "Set-Cookie",
            format!(
                "{SRP_SESSION_COOKIE_NAME}={token}; Path=/bnetserver; HttpOnly; Secure; SameSite=Lax"
            ),
        ),
    ]
}

pub(super) fn extract_cookie<'a>(
    headers: &'a HashMap<String, String>,
    cookie_name: &str,
) -> Option<&'a str> {
    let header = headers.get("cookie")?;
    for pair in header.split(';') {
        let trimmed = pair.trim();
        if let Some((name, value)) = trimmed.split_once('=')
            && name.trim() == cookie_name
        {
            let value = value.trim();
            if !value.is_empty() {
                return Some(value);
            }
        }
    }
    None
}

pub(super) fn srp_challenge_missing_account_response_like_cpp() -> HttpResponse {
    json_response(error_result("Account not found"))
}
