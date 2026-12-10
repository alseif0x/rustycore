// Reference Rust Core Wasm guest implementing RustyCore Module ABI v1 (#583 M4).
//
// Compile directly with:
//   rustc --edition 2024 --target wasm32-unknown-unknown --crate-type cdylib -O \
//     crates/wow-module-wasm/examples/rust_xp_policy_guest.rs -o rust_xp_policy_guest.wasm

#![no_std]

use core::panic::PanicInfo;

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {}
}

#[link(wasm_import_module = "rustycore")]
unsafe extern "C" {
    fn host_emit_self_message(ptr: i32, len: i32) -> i32;
    fn host_state_get_u64(key_ptr: i32, key_len: i32) -> i64;
    fn host_state_set_u64(key_ptr: i32, key_len: i32, value: i64) -> i32;
}

const KEY_LOGINS: &[u8] = b"login.count";
const GREETING: &[u8] = b"Welcome from Rust Wasm guest!";

#[unsafe(no_mangle)]
pub extern "C" fn rustycore_abi_version() -> i32 {
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn rustycore_capabilities() -> i32 {
    // CAP_XP_POLICY (1) | CAP_PLAYER_LOGIN (2)
    1 | 2
}

#[unsafe(no_mangle)]
pub extern "C" fn rustycore_on_xp_gain(
    _player_low: i64,
    _level: i32,
    _base_xp: i32,
    _source: i32,
) -> i64 {
    // MultiplyPercent(150) => kind=1, value=150
    ((1u64 << 32) | 150u64) as i64
}

#[unsafe(no_mangle)]
pub extern "C" fn rustycore_on_player_login(
    _player_low: i64,
    _level: i32,
    _map_id: i32,
    _first_login: i32,
) -> i32 {
    unsafe {
        let prev = host_state_get_u64(KEY_LOGINS.as_ptr() as i32, KEY_LOGINS.len() as i32);
        let next = if prev < 0 { 1 } else { prev + 1 };
        let _ = host_state_set_u64(KEY_LOGINS.as_ptr() as i32, KEY_LOGINS.len() as i32, next);
        let _ = host_emit_self_message(GREETING.as_ptr() as i32, GREETING.len() as i32);
    }
    0
}
