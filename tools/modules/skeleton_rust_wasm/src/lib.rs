//! __MODULE_DISPLAY__ — RustyCore Core Wasm ABI v1 guest (Rust, `wasm32-unknown-unknown`).
//!
//! Build with:
//!   python3 tools/modules/rustycore-module build-wasm __MODULE_DIR__
//!
//! Run in `world-modules --features wasm-modules` with:
//!   --wasm-module __MODULE_ID__=modules/__MODULE_DIR__/dist/__MODULE_CRATE__.wasm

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
const GREETING: &[u8] = b"__MODULE_DISPLAY__ active (Rust Wasm)!";

#[unsafe(no_mangle)]
pub extern "C" fn rustycore_abi_version() -> i32 {
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn rustycore_capabilities() -> i32 {
    // CAP_XP_POLICY (1 << 0) | CAP_PLAYER_LOGIN (1 << 1)
    1 | 2
}

#[unsafe(no_mangle)]
pub extern "C" fn rustycore_on_xp_gain(
    _player_low: i64,
    _level: i32,
    _base_xp: i32,
    _source: i32,
) -> i64 {
    // MultiplyPercent(125) => ((1u64 << 32) | 125u64)
    ((1u64 << 32) | 125u64) as i64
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
