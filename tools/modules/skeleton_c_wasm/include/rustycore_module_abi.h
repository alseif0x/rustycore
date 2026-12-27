/*
 * Copyright (c) 2026 alseif0x
 * RustyCore — WoW WotLK 3.4.3 server in Rust
 * Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html
 *
 * Core Wasm Module ABI v1 (#583 M4).
 *
 * Guests are pure Core Wasm (no WASI, filesystem, network, or DB imports).
 * Every guest exports `memory`, `rustycore_abi_version`, `rustycore_capabilities`,
 * and the hook exports corresponding to its declared capability bitmask.
 */

#ifndef RUSTYCORE_MODULE_ABI_H
#define RUSTYCORE_MODULE_ABI_H

#include <stdint.h>

#define RUSTYCORE_ABI_VERSION 1

/* Capability bitmask returned by rustycore_capabilities() */
#define RUSTYCORE_CAP_XP_POLICY    (1 << 0)
#define RUSTYCORE_CAP_PLAYER_LOGIN (1 << 1)
#define RUSTYCORE_CAP_CHAT_DECISION (1 << 2)
#define RUSTYCORE_CAP_XP_EXCLUSIVE (1 << 3)

/* XpPolicyContribution wire encoding: ((uint64_t)kind << 32) | (uint32_t)value */
#define RUSTYCORE_XP_PASS               0u
#define RUSTYCORE_XP_MULTIPLY_PERCENT   1u
#define RUSTYCORE_XP_FLAT_BONUS         2u
#define RUSTYCORE_XP_EXCLUSIVE_OVERRIDE 3u

static inline int64_t rustycore_xp_encode(uint32_t kind, uint32_t value) {
    return (int64_t)(((uint64_t)kind << 32) | (uint64_t)value);
}

/* Chat decision return codes */
#define RUSTYCORE_CHAT_ALLOW 0
#define RUSTYCORE_CHAT_DENY  1

/* Sandboxed host imports in module "rustycore" */
__attribute__((import_module("rustycore"), import_name("host_emit_self_message")))
extern int32_t host_emit_self_message(int32_t ptr, int32_t len);

__attribute__((import_module("rustycore"), import_name("host_state_get_u64")))
extern int64_t host_state_get_u64(int32_t key_ptr, int32_t key_len);

__attribute__((import_module("rustycore"), import_name("host_state_set_u64")))
extern int32_t host_state_set_u64(int32_t key_ptr, int32_t key_len, int64_t value);

#endif /* RUSTYCORE_MODULE_ABI_H */
