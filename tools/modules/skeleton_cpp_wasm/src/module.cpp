// __MODULE_DISPLAY__ — RustyCore Core Wasm ABI v1 guest (Freestanding C++20 SDK, #99).
//
// Build with:
//   python3 tools/modules/rustycore-module build-wasm __MODULE_DIR__
//
// Load in `world-modules --features wasm-modules` with:
//   --wasm-module __MODULE_ID__=modules/__MODULE_DIR__/dist/__MODULE_CRATE__.wasm

#include "rustycore_module_sdk.hpp"

namespace {
constexpr rustycore::StringView kLoginCountKey("cpp.login.count");
constexpr rustycore::StringView kGreeting("__MODULE_DISPLAY__ active (C++20 Wasm SDK)!");
} // namespace

extern "C" {

int32_t rustycore_abi_version(void) {
    return RUSTYCORE_ABI_VERSION;
}

int32_t rustycore_capabilities(void) {
    return RUSTYCORE_CAP_XP_POLICY | RUSTYCORE_CAP_PLAYER_LOGIN;
}

int64_t rustycore_on_xp_gain(int64_t /*player_low*/, int32_t /*level*/, int32_t /*base_xp*/, int32_t source) {
    if (source == static_cast<int32_t>(rustycore::XpSource::Quest)) {
        return rustycore::XpContribution::multiply_percent(125u).encoded;
    }
    return rustycore::XpContribution::flat_bonus(20).encoded;
}

int32_t rustycore_on_player_login(int64_t /*player_low*/, int32_t /*level*/, int32_t /*map_id*/, int32_t /*first_login*/) {
    int64_t prev = rustycore::host::state_get_u64(kLoginCountKey);
    uint64_t next = (prev < 0) ? 1ull : static_cast<uint64_t>(prev + 1);
    rustycore::host::state_set_u64(kLoginCountKey, next);
    rustycore::host::emit_self_message(kGreeting);
    return 0;
}

} // extern "C"
