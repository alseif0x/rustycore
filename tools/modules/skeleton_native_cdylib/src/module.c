/*
 * __MODULE_DISPLAY__ — RustyCore Dynamic Native C-ABI v1 plugin (.so / cdylib, #99).
 *
 * Trust contract: dynamic native modules execute IN-PROCESS with full server
 * privileges (NOT sandboxed). Use Core Wasm / WIT Component Model for sandboxing.
 *
 * Build with:
 *   python3 tools/modules/rustycore-module build-native __MODULE_DIR__
 *
 * Load in `world-modules --features wasm-modules` with:
 *   --native-module __MODULE_ID__=modules/__MODULE_DIR__/dist/lib__MODULE_CRATE__.so
 */

#include "rustycore_native_abi.h"

static const char KEY_LOGINS[] = "native.login.count";
static const char GREETING[] = "__MODULE_DISPLAY__ active (Dynamic Native C-ABI v1)!";

int32_t rustycore_native_abi_version(void) {
    return RUSTYCORE_NATIVE_ABI_VERSION;
}

int32_t rustycore_native_capabilities(void) {
    return RUSTYCORE_NATIVE_CAP_XP_POLICY | RUSTYCORE_NATIVE_CAP_PLAYER_LOGIN;
}

int64_t rustycore_native_on_xp_gain(
    const RustyCoreNativeHostV1* host,
    int64_t player_guid,
    int32_t level,
    int32_t base_xp,
    int32_t source
) {
    (void)host;
    (void)player_guid;
    (void)level;
    (void)base_xp;
    (void)source;
    return rustycore_native_xp_flat_bonus(35);
}

int32_t rustycore_native_on_player_login(
    const RustyCoreNativeHostV1* host,
    int64_t player_guid,
    int32_t level,
    int32_t map_id,
    int32_t first_login
) {
    (void)player_guid;
    (void)level;
    (void)map_id;
    (void)first_login;
    if (!host) {
        return -1;
    }
    int64_t prev = host->state_get_u64(host->host_ctx, KEY_LOGINS, (int32_t)(sizeof(KEY_LOGINS) - 1));
    int64_t next = (prev < 0) ? 1 : (prev + 1);
    host->state_set_u64(host->host_ctx, KEY_LOGINS, (int32_t)(sizeof(KEY_LOGINS) - 1), next);
    host->emit_self_message(host->host_ctx, GREETING, (int32_t)(sizeof(GREETING) - 1));
    return 0;
}
