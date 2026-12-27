/*
 * RustyCore Dynamic Native Module C-ABI v1 (#99).
 *
 * Trust contract (stated plainly):
 * Dynamic native shared libraries (.so / cdylib) are IN-PROCESS TRUSTED CODE,
 * NOT sandboxed plugins. They provide a versioned binary ABI and restart-free
 * loading/hot-reload without recompiling world-server. For sandboxed untrusted
 * or third-party extensions, use Core Wasm ABI v1 or Wasm Component Model (WIT).
 *
 * Required exported C symbols:
 *   int32_t rustycore_native_abi_version(void);    // must return 1
 *   int32_t rustycore_native_capabilities(void);   // non-zero bitmask
 *
 * Optional hook exports matching declared capabilities:
 *   int64_t rustycore_native_on_xp_gain(
 *       const RustyCoreNativeHostV1* host,
 *       int64_t player_guid, int32_t level, int32_t base_xp, int32_t source);
 *   int32_t rustycore_native_on_player_login(
 *       const RustyCoreNativeHostV1* host,
 *       int64_t player_guid, int32_t level, int32_t map_id, int32_t first_login);
 *   int32_t rustycore_native_on_chat_message(
 *       const RustyCoreNativeHostV1* host,
 *       int64_t player_guid, int32_t chat_kind, int32_t message_len);
 */
#ifndef RUSTYCORE_NATIVE_ABI_H
#define RUSTYCORE_NATIVE_ABI_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define RUSTYCORE_NATIVE_ABI_VERSION 1

#define RUSTYCORE_NATIVE_CAP_XP_POLICY     (1 << 0)
#define RUSTYCORE_NATIVE_CAP_PLAYER_LOGIN  (1 << 1)
#define RUSTYCORE_NATIVE_CAP_CHAT_DECISION (1 << 2)
#define RUSTYCORE_NATIVE_CAP_XP_EXCLUSIVE  (1 << 3)

#define RUSTYCORE_NATIVE_XP_SOURCE_KILL        0
#define RUSTYCORE_NATIVE_XP_SOURCE_QUEST       1
#define RUSTYCORE_NATIVE_XP_SOURCE_EXPLORATION 2
#define RUSTYCORE_NATIVE_XP_SOURCE_OTHER       3

#define RUSTYCORE_NATIVE_CHAT_ALLOW 0
#define RUSTYCORE_NATIVE_CHAT_DENY  1

typedef struct RustyCoreNativeHostV1 {
    uint32_t abi_version;
    void* host_ctx;
    int32_t (*emit_self_message)(void* host_ctx, const char* ptr, int32_t len);
    int64_t (*state_get_u64)(void* host_ctx, const char* key_ptr, int32_t key_len);
    int32_t (*state_set_u64)(void* host_ctx, const char* key_ptr, int32_t key_len, int64_t value);
} RustyCoreNativeHostV1;

static inline int64_t rustycore_native_xp_pass(void) {
    return 0;
}

static inline int64_t rustycore_native_xp_multiply_percent(uint32_t percent) {
    return ((int64_t)1 << 32) | (int64_t)percent;
}

static inline int64_t rustycore_native_xp_flat_bonus(int32_t bonus) {
    return ((int64_t)2 << 32) | (int64_t)(uint32_t)bonus;
}

static inline int64_t rustycore_native_xp_exclusive_override(uint32_t final_xp) {
    return ((int64_t)3 << 32) | (int64_t)final_xp;
}

#ifdef __cplusplus
}
#endif

#endif /* RUSTYCORE_NATIVE_ABI_H */
