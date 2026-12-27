/*
 * __MODULE_DISPLAY__ — RustyCore Core Wasm ABI v1 guest (C, clang/wasm-ld).
 *
 * Build with:
 *   python3 tools/modules/rustycore-module build-wasm __MODULE_DIR__
 *
 * Run in `world-modules --features wasm-modules` with:
 *   --wasm-module __MODULE_ID__=modules/__MODULE_DIR__/dist/__MODULE_CRATE__.wasm
 */

#include "rustycore_module_abi.h"

static const char KEY_LOGINS[] = "login.count";
static const char GREETING[] = "__MODULE_DISPLAY__ active (C Wasm)!";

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
    /* Add +15 flat bonus XP */
    return rustycore_xp_encode(RUSTYCORE_XP_FLAT_BONUS, 15u);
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
