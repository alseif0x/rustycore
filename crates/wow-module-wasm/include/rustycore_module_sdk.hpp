// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html
//
// Freestanding C++20 SDK over RustyCore Core Wasm Module ABI v1 (#99).
// Compile with:
//   clang++ --target=wasm32-unknown-unknown -std=c++20 -O2 -nostdlib \
//           -fno-exceptions -fno-rtti -ffreestanding \
//           -Wl,--no-entry -Wl,--export-all -Iinclude -o module.wasm src/module.cpp

#ifndef RUSTYCORE_MODULE_SDK_HPP
#define RUSTYCORE_MODULE_SDK_HPP

#include <stdint.h>

extern "C" {
#include "rustycore_module_abi.h"
}

namespace rustycore {

enum class XpSource : int32_t {
    Kill = 0,
    Quest = 1,
    Exploration = 2,
    Other = 3,
};

enum class ChatVerdict : int32_t {
    Allow = RUSTYCORE_CHAT_ALLOW,
    Deny = RUSTYCORE_CHAT_DENY,
};

struct XpContribution {
    int64_t encoded;

    static constexpr int64_t encode(uint32_t kind, uint32_t value) {
        return static_cast<int64_t>((static_cast<uint64_t>(kind) << 32) | static_cast<uint64_t>(value));
    }

    static constexpr XpContribution pass() {
        return {encode(RUSTYCORE_XP_PASS, 0u)};
    }
    static constexpr XpContribution multiply_percent(uint32_t percent) {
        return {encode(RUSTYCORE_XP_MULTIPLY_PERCENT, percent)};
    }
    static constexpr XpContribution flat_bonus(int32_t bonus) {
        return {encode(RUSTYCORE_XP_FLAT_BONUS, static_cast<uint32_t>(bonus))};
    }
    static constexpr XpContribution exclusive_override(uint32_t final_xp) {
        return {encode(RUSTYCORE_XP_EXCLUSIVE_OVERRIDE, final_xp)};
    }
};

struct StringView {
    const char* data;
    int32_t len;

    template <unsigned long N>
    constexpr StringView(const char (&literal)[N])
        : data(literal), len(static_cast<int32_t>(N - 1)) {}

    constexpr StringView(const char* ptr, int32_t length)
        : data(ptr), len(length) {}
};

namespace host {

inline int32_t emit_self_message(StringView msg) {
    return host_emit_self_message(
        static_cast<int32_t>(reinterpret_cast<uintptr_t>(msg.data)),
        msg.len
    );
}

inline int64_t state_get_u64(StringView key) {
    return host_state_get_u64(
        static_cast<int32_t>(reinterpret_cast<uintptr_t>(key.data)),
        key.len
    );
}

inline int32_t state_set_u64(StringView key, uint64_t value) {
    return host_state_set_u64(
        static_cast<int32_t>(reinterpret_cast<uintptr_t>(key.data)),
        key.len,
        static_cast<int64_t>(value)
    );
}

} // namespace host

} // namespace rustycore

#endif // RUSTYCORE_MODULE_SDK_HPP
