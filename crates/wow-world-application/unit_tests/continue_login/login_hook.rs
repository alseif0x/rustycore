// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Placement of the `player.login` hook port (#1445 H0).

const LOGIN: &str = include_str!("../../src/continue_login/login.rs");
const SOCIAL_BROADCAST: &str = include_str!("../../src/continue_login/social_broadcast.rs");

fn position_in(src: &str, name: &str, needle: &str) -> usize {
    src.find(needle)
        .unwrap_or_else(|| panic!("{name} must contain {needle:?}"))
}

/// C++ calls `OnPlayerLogin` last (`CharacterHandler.cpp:1390`): after the
/// login criteria and after the online mark. #169: the online mark persists
/// before any module observes the login.
#[test]
fn the_login_port_runs_last_after_the_online_mark() {
    let call = position_in(
        LOGIN,
        "login.rs",
        "super::social_broadcast::complete_login_online_broadcast_and_hook_like_cpp(",
    );
    let login_fn_end = position_in(LOGIN, "login.rs", "fn login_death_state(");
    assert!(call < login_fn_end);
    assert_eq!(
        LOGIN[call..login_fn_end].matches(".await").count(),
        1,
        "only the final online-broadcast/hook helper is awaited at the end of login"
    );

    let online = position_in(
        SOCIAL_BROADCAST,
        "social_broadcast.rs",
        "mark_player_online_like_cpp(",
    );
    let port = position_in(
        SOCIAL_BROADCAST,
        "social_broadcast.rs",
        "host.player_login_hook_like_cpp(&event);",
    );
    assert!(
        online < port,
        "the port must follow the persisted online mark"
    );
    let tail = &SOCIAL_BROADCAST[port..];
    assert_eq!(
        tail.matches(".await").count(),
        0,
        "nothing may be awaited after the module port: it is the last step"
    );
    assert_eq!(
        SOCIAL_BROADCAST
            .matches("player_login_hook_like_cpp(")
            .count(),
        1,
        "the login operation raises the hook exactly once"
    );
}

/// With no interested module the login reads nothing for the hook (#1445
/// review M1): the event (canonical Player reads that take the map lock) is
/// built only inside the interest query's branch, in its own block whose split
/// borrow ends before the port call.
#[test]
fn the_login_event_is_read_only_when_a_module_wants_it() {
    let gate = position_in(
        SOCIAL_BROADCAST,
        "social_broadcast.rs",
        "if host.player_login_hook_wanted_like_cpp() {",
    );
    let block = position_in(
        SOCIAL_BROADCAST,
        "social_broadcast.rs",
        "let login_hook_event = {",
    );
    let split = position_in(
        SOCIAL_BROADCAST,
        "social_broadcast.rs",
        "let (_, hub) = host.split_lifecycle_ref();",
    );
    let read = position_in(
        SOCIAL_BROADCAST,
        "social_broadcast.rs",
        "PlayerLoginHookEventLikeCpp::from_hub_like_cpp(hub, first_login)",
    );
    let close = gate
        + SOCIAL_BROADCAST[gate..]
            .find("        };\n")
            .expect("event block end");
    let port = position_in(
        SOCIAL_BROADCAST,
        "social_broadcast.rs",
        "host.player_login_hook_like_cpp(&event);",
    );
    assert!(gate < block && block < split && split < read && read < close && close < port);
    assert_eq!(
        SOCIAL_BROADCAST.matches("from_hub_like_cpp(").count(),
        1,
        "nothing else builds the event"
    );
    assert_eq!(
        SOCIAL_BROADCAST[..gate]
            .matches("player_login_hook")
            .count(),
        0,
        "no hook work happens before the interest query"
    );
}
