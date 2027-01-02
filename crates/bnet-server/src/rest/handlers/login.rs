//! Login packets.
//!
//! Separated from handlers.rs under #693.

use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RestRoute {
    GetLoginForm,
    PostLogin,
    PostLoginSrp,
    GetGameAccounts,
    GetPortal,
    PostRefreshLoginTicket,
}

pub(super) fn resolve_rest_route(method: &str, path: &str) -> Option<RestRoute> {
    match (method, path) {
        ("GET", "/bnetserver/login/") => Some(RestRoute::GetLoginForm),
        ("POST", "/bnetserver/login/") => Some(RestRoute::PostLogin),
        ("POST", "/bnetserver/login/srp/") => Some(RestRoute::PostLoginSrp),
        ("GET", "/bnetserver/gameAccounts/") => Some(RestRoute::GetGameAccounts),
        ("GET", "/bnetserver/portal/") => Some(RestRoute::GetPortal),
        ("POST", "/bnetserver/refreshLoginTicket/") => Some(RestRoute::PostRefreshLoginTicket),
        _ => None,
    }
}

pub(super) fn not_found_response(method: &str, path: &str) -> HttpResponse {
    tracing::warn!("REST fallback: {method} {path} — no matching route");
    HttpResponse {
        status_code: 404,
        status_text: "Not Found",
        headers: vec![],
        body: format!("Not found: {method} {path}"),
    }
}

/// Route an HTTP request to the appropriate handler.
pub async fn route(
    state: &AppState,
    method: &str,
    path: &str,
    headers: &HashMap<String, String>,
    body: Option<&[u8]>,
    remote_ip: IpAddr,
    connection_state: &mut RestConnectionState,
) -> HttpResponse {
    match resolve_rest_route(method, path) {
        Some(RestRoute::GetLoginForm) => get_form(state),
        Some(RestRoute::PostLogin) => {
            post_login(state, headers, body, remote_ip, connection_state).await
        }
        Some(RestRoute::PostLoginSrp) => {
            post_login_srp_challenge(state, body, remote_ip, connection_state).await
        }
        Some(RestRoute::GetGameAccounts) => get_game_accounts(state, headers).await,
        Some(RestRoute::GetPortal) => get_portal(state, remote_ip),
        Some(RestRoute::PostRefreshLoginTicket) => refresh_login_ticket(state, headers).await,
        None => not_found_response(method, path),
    }
}

// ── Handlers ─────────────────────────────────────────────────────────────────

/// GET /bnetserver/login/ — Return login form definition.
fn get_form(state: &AppState) -> HttpResponse {
    tracing::debug!("REST: GET /bnetserver/login/ — serving form");
    let form = FormResponse {
        form_type: "LOGIN_FORM",
        inputs: vec![
            FormInput {
                input_id: "account_name",
                input_type: "text",
                label: "E-mail",
                max_length: 320,
            },
            FormInput {
                input_id: "password",
                input_type: "password",
                label: "Password",
                max_length: 128,
            },
            FormInput {
                input_id: "log_in_submit",
                input_type: "submit",
                label: "Log In",
                max_length: 0,
            },
        ],
        srp_url: format!(
            "https://{}:{}/bnetserver/login/srp/",
            state.external_address, state.rest_port
        ),
        srp_js: None,
    };

    let json = serde_json::to_string(&form).unwrap_or_default();
    tracing::debug!("REST: form response = {json}");

    HttpResponse {
        status_code: 200,
        status_text: "OK",
        headers: login_form_headers_like_cpp(),
        body: json,
    }
}

/// POST /bnetserver/login/ — Authenticate with credentials (direct or SRP M1).
async fn post_login(
    state: &AppState,
    headers: &HashMap<String, String>,
    body: Option<&[u8]>,
    remote_ip: IpAddr,
    connection_state: &mut RestConnectionState,
) -> HttpResponse {
    let Some(body_bytes) = body else {
        return json_response(error_result("Missing body"));
    };

    let form: LoginForm = match serde_json::from_slice(body_bytes) {
        Ok(f) => f,
        Err(e) => {
            tracing::warn!("REST: invalid JSON in POST /bnetserver/login/: {e}");
            return json_response(error_result("Invalid request"));
        }
    };

    tracing::debug!(
        "REST: POST /bnetserver/login/ — {} inputs",
        form.inputs.len()
    );
    for input in &form.inputs {
        let val = if input.input_id == "password" {
            "***"
        } else {
            &input.value
        };
        tracing::debug!("  input: {} = {val}", input.input_id);
    }

    // Extract fields
    let account_name = find_input(&form, "account_name");
    let password = find_input(&form, "password");
    let client_a = find_input(&form, "public_A");
    let client_m1 = find_input(&form, "client_evidence_M1");

    // SRP challenge-response flow (client sends A and M1)
    if let (Some(a_hex), Some(m1_hex)) = (client_a, client_m1) {
        return post_login_srp_verify(state, headers, &a_hex, &m1_hex, remote_ip, connection_state)
            .await;
    }

    // Direct password verification
    let Some(email) = account_name else {
        return json_response(error_result("Missing account name"));
    };
    let Some(password) = password else {
        return json_response(error_result("Missing password"));
    };

    let email_normalized = utf8_to_upper_only_latin_like_cpp(&email);
    let username = srp_username(&email_normalized);

    // Query account
    let mut stmt = state
        .login_db
        .prepare(LoginStatements::SEL_BNET_AUTHENTICATION);
    stmt.set_string(0, &email_normalized);
    let result = match state.login_db.query(&stmt).await {
        Ok(r) => r,
        Err(e) => {
            tracing::error!("DB error during login: {e}");
            return json_response(error_result("Internal error"));
        }
    };

    if result.is_empty() {
        return json_response(error_result("Invalid credentials"));
    }

    // Columns: id(0), srp_version(1), salt(2), verifier(3), failed_logins(4),
    //          LoginTicket(5), LoginTicketExpiry(6), isBanned(7)
    let account_id: u32 = result.read(0);
    let failed_logins: u32 = result.try_read::<u32>(4).unwrap_or(0);
    let is_banned: bool = result.try_read::<bool>(7).unwrap_or(false);
    // Note: srp_version is tinyint(4) (signed) in MySQL → i8 in sqlx
    let srp_version: u8 = result.try_read::<i8>(1).map(|v| v as u8).unwrap_or(1);
    let salt: Vec<u8> = result.try_read::<Vec<u8>>(2).unwrap_or_default();
    let verifier: Vec<u8> = result.try_read::<Vec<u8>>(3).unwrap_or_default();

    let version = if srp_version == 2 {
        SrpVersion::V2
    } else {
        SrpVersion::V1
    };
    let password_for_srp = if version == SrpVersion::V1 {
        utf8_to_upper_only_latin_like_cpp(&password)
    } else {
        password
    };

    tracing::info!(
        "SRP login: version={:?}, salt_len={}, verifier_len={}, salt_first8={:02x?}, verifier_first8={:02x?}",
        version,
        salt.len(),
        verifier.len(),
        &salt[..salt.len().min(8)],
        &verifier[..verifier.len().min(8)],
    );
    let srp = BnetSrp6::new(
        version,
        SrpHashFunction::Sha256,
        &username,
        &salt,
        &verifier,
    );
    tracing::info!(
        "SRP: checking credentials for user={}, password_len={}",
        &username[..username.len().min(16)],
        password_for_srp.len()
    );
    if srp.check_credentials(&username, &password_for_srp) {
        match create_login_ticket(state, account_id).await {
            Ok(ticket) => json_response(AuthResult {
                authentication_state: "DONE",
                error_code: None,
                error_message: None,
                url: None,
                login_ticket: Some(ticket),
                server_evidence_m2: None,
            }),
            Err(e) => json_response(error_result(&e.to_string())),
        }
    } else {
        apply_wrong_password_policy_like_cpp(
            state,
            account_id,
            &email_normalized,
            failed_logins,
            is_banned,
            remote_ip,
        )
        .await;
        json_response(error_result("Invalid credentials"))
    }
}

async fn post_login_srp_verify(
    state: &AppState,
    headers: &HashMap<String, String>,
    a_hex: &str,
    m1_hex: &str,
    remote_ip: IpAddr,
    connection_state: &mut RestConnectionState,
) -> HttpResponse {
    let fallback_token = connection_state.bnet_srp_token.take();
    let session_token = extract_cookie(headers, SRP_SESSION_COOKIE_NAME)
        .map(str::to_string)
        .or(fallback_token);

    if let Some(token) = session_token
        && let Some(session) = state.srp_sessions.take(&token, remote_ip)
    {
        let proof = hex_decode_strict(a_hex)
            .zip(hex_decode_strict(m1_hex))
            .and_then(|(a_bytes, m1_bytes)| {
                session.srp.verify_client_evidence(&a_bytes, &m1_bytes)
            });

        if let Some(proof) = proof {
            let m2_hex = hex_encode(proof.server_evidence_bytes_be());
            return match create_login_ticket(state, session.account_id).await {
                Ok(ticket) => json_response(AuthResult {
                    authentication_state: "DONE",
                    error_code: None,
                    error_message: None,
                    url: None,
                    login_ticket: Some(ticket),
                    server_evidence_m2: Some(m2_hex),
                }),
                Err(e) => json_response(AuthResult {
                    authentication_state: "LOGIN",
                    error_code: Some("UNABLE_TO_DECODE".to_string()),
                    error_message: Some(e.to_string()),
                    url: None,
                    login_ticket: None,
                    server_evidence_m2: None,
                }),
            };
        }

        apply_wrong_password_policy_for_email(
            state,
            session.account_id,
            &session.email_normalized,
            remote_ip,
        )
        .await;
    }

    json_response(error_result("Invalid credentials"))
}

async fn apply_wrong_password_policy_for_email(
    state: &AppState,
    account_id: u32,
    email_normalized: &str,
    remote_ip: IpAddr,
) {
    let mut stmt = state
        .login_db
        .prepare(LoginStatements::SEL_BNET_AUTHENTICATION);
    stmt.set_string(0, email_normalized);
    let (failed_logins, is_banned) = match state.login_db.query(&stmt).await {
        Ok(result) if !result.is_empty() => (
            result.try_read::<u32>(4).unwrap_or(0),
            result.try_read::<bool>(7).unwrap_or(false),
        ),
        Ok(_) => (0, false),
        Err(e) => {
            tracing::warn!(
                "DB error loading wrong-password counters after failed SRP for account {account_id}: {e}"
            );
            return;
        }
    };

    apply_wrong_password_policy_like_cpp(
        state,
        account_id,
        email_normalized,
        failed_logins,
        is_banned,
        remote_ip,
    )
    .await;
}

/// POST /bnetserver/login/srp/ — SRP challenge request.
async fn post_login_srp_challenge(
    state: &AppState,
    body: Option<&[u8]>,
    remote_ip: IpAddr,
    connection_state: &mut RestConnectionState,
) -> HttpResponse {
    tracing::debug!("REST: POST /bnetserver/login/srp/ — SRP challenge request");

    let Some(body_bytes) = body else {
        return json_error_response(400, "Bad Request", "Missing body");
    };
    let form: LoginForm = match serde_json::from_slice(body_bytes) {
        Ok(f) => f,
        Err(e) => {
            tracing::warn!("REST: invalid JSON in POST /bnetserver/login/srp/: {e}");
            return json_error_response(400, "Bad Request", "Invalid JSON");
        }
    };

    let Some(email) = find_input(&form, "account_name") else {
        return json_error_response(400, "Bad Request", "Missing account_name");
    };

    let email_normalized = utf8_to_upper_only_latin_like_cpp(&email);
    let username = srp_username(&email_normalized);

    let mut stmt = state
        .login_db
        .prepare(LoginStatements::SEL_BNET_CHECK_PASSWORD_BY_EMAIL);
    stmt.set_string(0, &email_normalized);
    let result = match state.login_db.query(&stmt).await {
        Ok(r) => r,
        Err(e) => {
            tracing::error!("DB error during SRP challenge: {e}");
            return json_error_response(500, "Internal Server Error", "Internal error");
        }
    };

    if result.is_empty() {
        return srp_challenge_missing_account_response_like_cpp();
    }

    // Columns: id(0), srp_version(1), salt(2), verifier(3)
    let account_id: u32 = result.read(0);
    // Note: srp_version is tinyint(4) (signed) in MySQL → i8 in sqlx
    let srp_version: u8 = result.try_read::<i8>(1).map(|v| v as u8).unwrap_or(1);
    let salt: Vec<u8> = result.try_read::<Vec<u8>>(2).unwrap_or_default();
    let verifier: Vec<u8> = result.try_read::<Vec<u8>>(3).unwrap_or_default();

    let version = if srp_version == 2 {
        SrpVersion::V2
    } else {
        SrpVersion::V1
    };
    let srp = BnetSrp6::new(
        version,
        SrpHashFunction::Sha256,
        &username,
        &salt,
        &verifier,
    );
    let challenge = srp.challenge(&email_normalized);

    let response = SrpLoginChallenge {
        version: challenge.version,
        iterations: challenge.iterations,
        modulus: hex_encode(&challenge.modulus),
        generator: hex_encode(&challenge.generator),
        hash_function: challenge.hash_function,
        username: challenge.username,
        salt: hex_encode(&challenge.salt),
        public_b: hex_encode(&challenge.public_b),
    };

    let token = make_srp_session_token();
    state.srp_sessions.insert(
        token.clone(),
        BnetRestSrpState {
            srp,
            account_id,
            email_normalized,
        },
        remote_ip,
    );
    connection_state.bnet_srp_token = Some(token.clone());

    let body = serde_json::to_string(&response).unwrap_or_default();

    HttpResponse {
        status_code: 200,
        status_text: "OK",
        headers: srp_challenge_headers_with_cookie(&token),
        body,
    }
}

/// GET /bnetserver/portal/
fn get_portal(state: &AppState, remote_ip: IpAddr) -> HttpResponse {
    tracing::debug!("REST: GET /bnetserver/portal/");
    let host = if remote_ip.is_loopback() {
        &state.local_address
    } else {
        &state.external_address
    };
    let body = format!("{host}:{}", state.rpc_port);

    HttpResponse {
        status_code: 200,
        status_text: "OK",
        headers: vec![("Content-Type", "text/plain".to_string())],
        body,
    }
}

fn find_input(form: &LoginForm, id: &str) -> Option<String> {
    form.inputs
        .iter()
        .find(|i| i.input_id == id)
        .map(|i| i.value.clone())
}
