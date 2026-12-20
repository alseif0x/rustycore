// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.147 `LOOT_INSIGNIA` delivery (`Player::RemovedInsignia`,
//! `Player.cpp:8688-8708`, `Loot.h:112,125-126`, `L3`/`L12` / `#48`).

use wow_core::ObjectGuid;
use wow_loot::CreatureLoot;
use wow_packet::packets::item::ItemInstance;
use wow_packet::packets::loot::{LOOT_TYPE_INSIGNIA_LIKE_CPP, LootItemData, LootResponse};
use wow_world_loot::loot_type_for_client_like_cpp;

use super::{
    LootSessionHostLikeCpp, generate_represented_creature_loot_items_for_player_like_cpp,
    next_represented_loot_object_guid_like_cpp,
};

/// C++ `PLAYER_CORPSE_LOOT_ENTRY` (`Player.cpp:8697, 8701`): creature loot template entry `1`.
pub const PLAYER_CORPSE_LOOT_ENTRY_LIKE_CPP: u32 = 1;
/// C++ `BATTLEGROUND_AV` map id (`30`, Alterac Valley).
pub const MAP_ALTERAC_VALLEY_LIKE_CPP: u16 = 30;
/// C++ `AREA_WINTERGRASP` zone id (`4197`).
pub const AREA_WINTERGRASP_LIKE_CPP: u32 = 4197;

/// Exact C++ `Player::RemovedInsignia` (`Player.cpp:8705`) gold formula:
/// `uint32(urand(50, 150) * 0.016f * std::pow(float(victim_level) / 5.76f, 2.5f) * rate_drop_money)`.
#[must_use]
pub fn insignia_loot_gold_like_cpp(
    victim_level: u8,
    roll_50_to_150: u32,
    rate_drop_money: f32,
) -> u32 {
    let roll = roll_50_to_150.clamp(50, 150) as f32;
    let level = f32::from(victim_level.max(1));
    let raw = roll * 0.016_f32 * (level / 5.76_f32).powf(2.5_f32) * rate_drop_money.max(0.0);
    raw.clamp(0.0, u32::MAX as f32) as u32
}

/// Build, register, and deliver `LOOT_INSIGNIA` (`21` -> client `AcquireReason = LOOT_SKINNING = 6`)
/// for a player corpse converted to lootable bones by `SPELL_EFFECT_SKIN_PLAYER_CORPSE (116)`.
pub async fn deliver_insignia_corpse_loot_like_cpp<H: LootSessionHostLikeCpp>(
    host: &mut H,
    player_guid: ObjectGuid,
    bones_guid: ObjectGuid,
    victim_level: u8,
    map_id: u16,
    zone_id: u32,
) {
    if !bones_guid.is_corpse() || player_guid.is_empty() {
        return;
    }

    let roll = wow_core::urand_like_cpp(50, 150);
    let coins = insignia_loot_gold_like_cpp(
        victim_level,
        roll,
        host.loot_drop_rates_like_cpp().money,
    );

    let mut items = if map_id == MAP_ALTERAC_VALLEY_LIKE_CPP || zone_id == AREA_WINTERGRASP_LIKE_CPP
    {
        generate_represented_creature_loot_items_for_player_like_cpp(
            host,
            PLAYER_CORPSE_LOOT_ENTRY_LIKE_CPP,
            player_guid,
        )
        .await
        .unwrap_or_default()
    } else {
        Vec::new()
    };
    for entry in &mut items {
        entry.add_allowed_looter_like_cpp(player_guid);
    }

    let loot_guid =
        next_represented_loot_object_guid_like_cpp(host, bones_guid).unwrap_or(bones_guid);
    let unlooted_count = items
        .iter()
        .filter(|entry| !entry.taken)
        .count()
        .min(usize::from(u8::MAX)) as u8;

    let wire_items: Vec<LootItemData> = items
        .iter()
        .filter(|entry| entry.visible_in_represented_free_for_all_view_like_cpp(player_guid))
        .map(|entry| LootItemData {
            item_type: 0,
            ui_type: entry.free_for_all_ui_type_like_cpp(),
            can_trade_to_tap_list: false,
            loot: ItemInstance {
                item_id: entry.item_id as i32,
                ..ItemInstance::default()
            },
            loot_list_id: entry.loot_list_id,
            quantity: entry.quantity,
            loot_item_type: 0,
        })
        .collect();

    host.loot_mut().insert_cached_loot_for_owner_like_cpp(
        bones_guid,
        CreatureLoot {
            loot_guid,
            coins,
            unlooted_count,
            loot_type: LOOT_TYPE_INSIGNIA_LIKE_CPP,
            dungeon_encounter_id: 0,
            loot_method: 0,
            loot_master: ObjectGuid::EMPTY,
            round_robin_player: ObjectGuid::EMPTY,
            player_ffa_items: Vec::new(),
            players_looting: vec![player_guid],
            allowed_looters: vec![player_guid],
            items,
            looted_by_player: false,
        },
    );
    host.loot_mut().set_active_loot_guid(bones_guid);
    host.loot_mut()
        .ensure_represented_player_looting_like_cpp(bones_guid, player_guid);

    // C++ `Loot::GetLootTypeForClient` (`Loot.h:125-126`): `LOOT_INSIGNIA (21)` -> `LOOT_SKINNING (6)`.
    host.send_packet(&LootResponse {
        owner: bones_guid,
        loot_obj: loot_guid,
        failure_reason: 0,
        acquire_reason: loot_type_for_client_like_cpp(LOOT_TYPE_INSIGNIA_LIKE_CPP),
        loot_method: 0,
        threshold: 2,
        coins,
        items: wire_items,
        currencies: Vec::new(),
        acquired: true,
        ae_looting: false,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insignia_loot_gold_formula_matches_cpp_player_removed_insignia() {
        // C++ comment Player.cpp:8704: "lvl10: ~6copper, lvl70: ~9silver"
        assert_eq!(insignia_loot_gold_like_cpp(10, 100, 1.0), 6);
        assert_eq!(insignia_loot_gold_like_cpp(70, 100, 1.0), 823);
        assert_eq!(insignia_loot_gold_like_cpp(80, 100, 1.0), 1150);
        assert_eq!(insignia_loot_gold_like_cpp(80, 150, 2.0), 3450);
    }
}
