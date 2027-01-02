//! REST API handler implementations.

use rand::Rng;
use std::collections::HashMap;
use std::net::IpAddr;
use wow_crypto::{
    BnetSrp6, SrpHashFunction, SrpVersion, srp_username, utf8_to_upper_only_latin_like_cpp,
};
use wow_database::LoginStatements;

use super::HttpResponse;
use super::types::*;
use crate::state::{AppState, BnetRestSrpState};

mod encoding;
mod login;
mod responses;
mod srp;
mod tickets;
mod wrong_password;

pub use login::route;
pub use tickets::RestConnectionState;

use encoding::{decode_base64_standard_like_cpp, hex_decode_strict, hex_encode};

use responses::{error_result, json_error_response, json_response};

use srp::{
    SRP_SESSION_COOKIE_NAME, extract_cookie, make_srp_session_token,
    srp_challenge_headers_with_cookie, srp_challenge_missing_account_response_like_cpp,
};

use tickets::{
    create_login_ticket, get_game_accounts, login_form_headers_like_cpp, refresh_login_ticket,
};

use wrong_password::apply_wrong_password_policy_like_cpp;

#[cfg(test)]
use login::{RestRoute, not_found_response, resolve_rest_route};
#[cfg(test)]
use tickets::{extract_auth_ticket, make_login_ticket, redact_login_ticket};
#[cfg(test)]
use wrong_password::wrong_password_remote_ip_like_cpp;

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;
