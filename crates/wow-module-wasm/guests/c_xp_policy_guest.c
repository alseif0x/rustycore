/*
 * Reference C Core Wasm guest implementing RustyCore Module ABI v1 (#583 M4).
 *
 * Build with clang/wasm-ld:
 *   clang --target=wasm32-unknown-unknown -O2 -nostdlib -ffreestanding \
 *     -Wl,--no-entry -Wl,--export-all -I../include \
 *     -o c_xp_policy_guest.wasm c_xp_policy_guest.c
 */

#include "rustycore_module_abi.h"

static const char KEY_LOGINS[] = "login.count";
static const char GREETING[] = "Welcome from C Wasm guest!";

int32_t rustycore_abi_version(void) {
    return RUSTYCORE_ABI_VERSION;
}

int32_t rustycore_capabilities(void) {
    return RUSTYCORE_CAP_XP_POLICY | RUSTYCORE_CAP_PLAYER_LOGIN;
}

int64_t rustycore_on_xp_gain(int64_t player_low, int32_t level, int32_t base_xp, int32_t source) {
    (void)player_low;
    (void)level;
    (void)base_xp;
    (void)source;
    /* Add +25 flat bonus XP */
    return rustycore_xp_encode(RUSTYCORE_XP_FLAT_BONUS, 25u);
}

int32_t rustycore_on_player_login(
    int64_t player_low,
    int32_t level,
    int32_t map_id,
    int32_t first_login
) {
    (void)player_low;
    (void)level;
    (void)map_id;
    (void)first_login;
    int64_t prev = host_state_get_u64((int32_t)(uintptr_t)KEY_LOGINS, (int32_t)(sizeof(KEY_LOGINS) - 1));
    int64_t next = (prev < 0) ? 1 : (prev + 1);
    host_state_set_u64((int32_t)(uintptr_t)KEY_LOGINS, (int32_t)(sizeof(KEY_LOGINS) - 1), next);
    host_emit_self_message((int32_t)(uintptr_t)GREETING, (int32_t)(sizeof(GREETING) - 1));
    return 0;
}
