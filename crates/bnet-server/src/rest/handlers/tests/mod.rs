//! Tests for the handlers module.
//!
//! Separated from handlers.rs under #687.

use super::*;
use std::net::{Ipv4Addr, Ipv6Addr};

#[test]
fn bot_login_bypass_routes_are_not_routed_and_return_404() {
    assert_eq!(resolve_rest_route("POST", "/login/srp/"), None);
    assert_eq!(resolve_rest_route("POST", "/login/"), None);
    assert_eq!(resolve_rest_route("GET", "/login/"), None);

    let srp_resp = not_found_response("POST", "/login/srp/");
    assert_eq!(srp_resp.status_code, 404);
    assert_eq!(srp_resp.status_text, "Not Found");

    let login_resp = not_found_response("POST", "/login/");
    assert_eq!(login_resp.status_code, 404);
    assert_eq!(login_resp.status_text, "Not Found");

    assert_eq!(
        resolve_rest_route("GET", "/bnetserver/login/"),
        Some(RestRoute::GetLoginForm)
    );
    assert_eq!(
        resolve_rest_route("POST", "/bnetserver/login/"),
        Some(RestRoute::PostLogin)
    );
    assert_eq!(
        resolve_rest_route("POST", "/bnetserver/login/srp/"),
        Some(RestRoute::PostLoginSrp)
    );
}

#[test]
fn wrong_password_remote_ip_uses_peer_ip_and_ignores_forwarded_for() {
    let peer_v4 = IpAddr::V4(Ipv4Addr::new(198, 51, 100, 42));
    let peer_v6 = IpAddr::V6(Ipv6Addr::LOCALHOST);
    let _spoofed_headers = HashMap::from([(
        "x-forwarded-for".to_string(),
        "203.0.113.99, 10.0.0.1".to_string(),
    )]);

    assert_eq!(wrong_password_remote_ip_like_cpp(peer_v4), "198.51.100.42");
    assert_eq!(wrong_password_remote_ip_like_cpp(peer_v6), "::1");
    assert_ne!(wrong_password_remote_ip_like_cpp(peer_v4), "203.0.113.99");
}

#[test]
fn login_form_headers_do_not_set_cookie_like_cpp() {
    let headers = login_form_headers_like_cpp();

    assert_eq!(
        headers,
        vec![("Content-Type", "application/json;charset=utf-8".to_string())]
    );
    assert!(
        !headers
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("Set-Cookie"))
    );
}

#[test]
fn srp_challenge_headers_set_secure_httponly_samesite_cookie() {
    let headers = srp_challenge_headers_with_cookie("ABCD1234");

    assert_eq!(
        headers,
        vec![
            ("Content-Type", "application/json;charset=utf-8".to_string()),
            (
                "Set-Cookie",
                "JSESSIONID=ABCD1234; Path=/bnetserver; HttpOnly; Secure; SameSite=Lax".to_string(),
            ),
        ]
    );
}

#[test]
fn extract_cookie_reads_srp_session_cookie_and_ignores_other_cookies() {
    let headers = HashMap::from([(
        "cookie".to_string(),
        "foo=bar; JSESSIONID=DEADBEEF1234; theme=dark".to_string(),
    )]);
    assert_eq!(
        extract_cookie(&headers, SRP_SESSION_COOKIE_NAME),
        Some("DEADBEEF1234")
    );

    let empty = HashMap::from([("cookie".to_string(), "JSESSIONID=   ".to_string())]);
    assert_eq!(extract_cookie(&empty, SRP_SESSION_COOKIE_NAME), None);
}

#[test]
fn hex_encode_uses_cpp_uppercase() {
    assert_eq!(hex_encode(&[0x00, 0x0a, 0xbc, 0xff]), "000ABCFF");
}

#[test]
fn hex_decode_strict_rejects_malformed_and_decodes_valid_hex() {
    assert_eq!(
        hex_decode_strict("000aBCff"),
        Some(vec![0x00, 0x0a, 0xbc, 0xff])
    );
    assert_eq!(hex_decode_strict("1AB"), Some(vec![0x01, 0xab]));
    assert_eq!(hex_decode_strict(""), None);
    assert_eq!(hex_decode_strict("ZZZZ"), None);
    assert_eq!(hex_decode_strict("00éé"), None);
}

#[test]
fn make_login_ticket_uses_cpp_uppercase_hex() {
    let ticket = make_login_ticket();
    let Some(hex) = ticket.strip_prefix("TC-") else {
        panic!("ticket must use TC- prefix");
    };

    assert_eq!(hex.len(), 40);
    assert!(hex.bytes().all(|byte| byte.is_ascii_hexdigit()));
    assert!(!hex.bytes().any(|byte| matches!(byte, b'a'..=b'f')));
}

#[test]
fn redact_login_ticket_masks_secret_material() {
    let ticket = "TC-0123456789ABCDEF0123456789ABCDEF01234567";
    let redacted = redact_login_ticket(ticket);

    assert!(redacted.starts_with("TC-0123***"));
    assert!(redacted.contains("len=43"));
    assert!(!redacted.contains("89ABCDEF"));
    assert!(!redacted.contains(ticket));
}

#[test]
fn srp_challenge_missing_account_returns_done_like_cpp() {
    let response = srp_challenge_missing_account_response_like_cpp();

    assert_eq!(response.status_code, 200);
    assert_eq!(
        response.headers,
        vec![("Content-Type", "application/json;charset=utf-8".to_string())]
    );

    let body: serde_json::Value = serde_json::from_str(&response.body).unwrap();
    assert_eq!(body["authentication_state"], "DONE");
    assert!(body["error_code"].is_null());
    assert!(body["error_message"].is_null());
    assert!(body["login_ticket"].is_null());
    assert!(body["server_evidence_M2"].is_null());
}

#[test]
fn extract_auth_ticket_decodes_basic_and_truncates_at_colon_like_cpp() {
    let headers = HashMap::from([(
        "authorization".to_string(),
        "Basic VElDS0VUOnNlY3JldA==".to_string(),
    )]);

    assert_eq!(extract_auth_ticket(&headers).as_deref(), Some("TICKET"));
}

#[test]
fn extract_auth_ticket_decodes_without_basic_prefix_like_cpp() {
    let headers = HashMap::from([("authorization".to_string(), "VEMtYWJjMTIzOg==".to_string())]);

    assert_eq!(extract_auth_ticket(&headers).as_deref(), Some("TC-abc123"));
}

#[test]
fn extract_auth_ticket_accepts_decoded_value_without_colon_like_cpp() {
    let headers = HashMap::from([("authorization".to_string(), "VEMtcmF3".to_string())]);

    assert_eq!(extract_auth_ticket(&headers).as_deref(), Some("TC-raw"));
}

#[test]
fn extract_auth_ticket_rejects_invalid_or_empty_ticket_like_cpp() {
    let invalid = HashMap::from([("authorization".to_string(), "Basic not base64".to_string())]);
    let empty = HashMap::from([("authorization".to_string(), "Og==".to_string())]);

    assert_eq!(extract_auth_ticket(&invalid), None);
    assert_eq!(extract_auth_ticket(&empty), None);
}

#[test]
fn login_refresh_result_serializes_extended_ticket_shape_like_cpp() {
    let body = serde_json::to_string(&LoginRefreshResult {
        login_ticket_expiry: Some(1_700_000_600),
        is_expired: None,
    })
    .unwrap();

    assert_eq!(body, r#"{"login_ticket_expiry":1700000600}"#);
}

#[test]
fn login_refresh_result_serializes_expired_ticket_shape_like_cpp() {
    let body = serde_json::to_string(&LoginRefreshResult {
        login_ticket_expiry: None,
        is_expired: Some(true),
    })
    .unwrap();

    assert_eq!(body, r#"{"is_expired":true}"#);
}
