// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.147 outer post-cast deferred-signal consumers (`L3`/`L12`/`L27` / `#48`),
//! invoked right after `wow_world_spell::handle_spell_cast_entry_with_catalogs_like_cpp`
//! strictly outside `MapManager` and spell signal queue locks:
//! - `LOOT_INSIGNIA` delivery for corpses converted by `SPELL_EFFECT_SKIN_PLAYER_CORPSE (116)`
//!   (`Player::RemovedInsignia`, `Player.cpp:8688-8708`).
//! - COMMIT-fenced `SPELL_EFFECT_UNLOCK_GUILD_VAULT_TAB (173)` -> `Guild::HandleBuyBankTab`
//!   (`SpellEffects.cpp:5265-5274`, `Guild.cpp:1612-1648`) with `GuildPersistencePortLikeCpp`,
//!   `SMSG_GUILD_EVENT_TAB_ADDED` (`0x29F3`, `CONNECTION_TYPE_REALM`), and
//!   `SMSG_GUILD_PERMISSIONS_QUERY_RESULTS`.

use tracing::warn;
use wow_data::{CreatureDifficultyStoreLikeCpp, GlyphPropertiesStore};
use wow_world_core::session::ItemValuationCatalogsLikeCpp;
use wow_world_core::session::connection_identity::unix_now;
use wow_world_spell::{
    SpellBatch6SignalLikeCpp, TalentHostLikeCpp, push_spell_batch6_signal_like_cpp,
    take_pending_insignia_loots_like_cpp, take_pending_profession_loot_signals_like_cpp,
    take_spell_batch6_signals_like_cpp,
};

use crate::creature_damage::CreatureDamageHostLikeCpp;
use crate::player_items_session::LoadedItemModsHostLikeCpp;

/// Drain and apply outer post-cast signals (`LOOT_INSIGNIA`, profession salvage /
/// gathering loot, pet lifecycle, Dual Talent Specialization, and COMMIT-fenced
/// `UnlockGuildVaultTab`) for the current session player strictly outside `MapManager`.
pub async fn drain_outer_post_cast_signals_like_cpp<H>(host: &mut H)
where
    H: CreatureDamageHostLikeCpp + TalentHostLikeCpp + LoadedItemModsHostLikeCpp,
{
    drain_outer_post_cast_signals_with_glyphs_like_cpp(host, None, None, None).await;
}

/// Same as [`drain_outer_post_cast_signals_like_cpp`], passing the session's
/// shared [`ItemValuationCatalogsLikeCpp`] and [`CreatureDifficultyStoreLikeCpp`]
/// for live `Disenchant`, `Skinning`, and `Pickpocket` resolution.
pub async fn drain_outer_post_cast_signals_with_catalogs_like_cpp<H>(
    host: &mut H,
    item_valuation: Option<&ItemValuationCatalogsLikeCpp>,
    creature_difficulty: Option<&CreatureDifficultyStoreLikeCpp>,
) where
    H: CreatureDamageHostLikeCpp + TalentHostLikeCpp + LoadedItemModsHostLikeCpp,
{
    drain_outer_post_cast_signals_with_glyphs_like_cpp(
        host,
        item_valuation,
        creature_difficulty,
        None,
    )
    .await;
}

/// Full outer post-cast signal drain including `GlyphPropertiesStore` for live
/// Dual Talent Specialization (`ActivateTalentGroup` / `SetBonusTalentGroupCount`).
pub async fn drain_outer_post_cast_signals_with_glyphs_like_cpp<H>(
    host: &mut H,
    item_valuation: Option<&ItemValuationCatalogsLikeCpp>,
    creature_difficulty: Option<&CreatureDifficultyStoreLikeCpp>,
    glyph_properties: Option<&GlyphPropertiesStore>,
) where
    H: CreatureDamageHostLikeCpp + TalentHostLikeCpp + LoadedItemModsHostLikeCpp,
{
    let Some(player_guid) = host.player_guid() else {
        return;
    };

    // 1. Deliver `LOOT_INSIGNIA` loot windows for any corpses converted to bones in this cast.
    for pending in take_pending_insignia_loots_like_cpp(player_guid) {
        wow_world_loot_ops::deliver_insignia_corpse_loot_like_cpp(
            host,
            player_guid,
            pending.bones_guid,
            pending.victim_level,
            pending.map_id,
            pending.zone_id,
        )
        .await;
    }

    // 1b. Deliver Wave P2.208 profession salvage & gathering loot windows
    // (`Disenchant`, `Prospecting`, `Milling`, `Skinning`, `Pickpocket`).
    for signal in take_pending_profession_loot_signals_like_cpp(player_guid) {
        wow_world_loot_ops::deliver_profession_loot_signal_like_cpp(
            host,
            item_valuation,
            creature_difficulty,
            player_guid,
            signal,
        )
        .await;
    }

    // 1c. Deliver Wave P2.210 Hunter/Warlock pet lifecycle signals
    // (`CallHunterPet`, `PersistAndInitializePet`, `FeedPet`).
    crate::pet_lifecycle_live::drain_pending_pet_lifecycle_signals_like_cpp(host, player_guid)
        .await;

    // 1d. Deliver Wave P2.211 Dual Talent Specialization signals
    // (`SetBonusGroups` / `ActivateGroup`).
    crate::talent_spec_live::drain_pending_talent_spec_signals_like_cpp(
        host,
        player_guid,
        glyph_properties,
    )
    .await;

    // 1e. Deliver Wave P2.213 destructible building damage/repair/state-change packets,
    // `sEventScripts` triggers, and SotA/IoC/Wintergrasp `DestroyGate` updates.
    crate::destructible_building_live::drain_pending_destructible_building_events_like_cpp(
        host,
        player_guid,
    );

    // 2. Drain `UnlockGuildVaultTab (173)` signals, re-queuing all unrelated Batch 6 signals.
    let signals = take_spell_batch6_signals_like_cpp(player_guid);
    if signals.is_empty() {
        return;
    }
    let mut tab_indices = Vec::new();
    for signal in signals {
        match signal {
            SpellBatch6SignalLikeCpp::UnlockGuildVaultTab { tab_index } => {
                tab_indices.push(tab_index);
            }
            other => {
                push_spell_batch6_signal_like_cpp(player_guid, other);
            }
        }
    }

    for tab_index in tab_indices {
        let now_unix = unix_now().max(0) as u64;
        let Some(player_money) =
            wow_world_loot_ops::LootSessionHostLikeCpp::resolved_player_money_like_cpp(host)
        else {
            continue;
        };
        let Some(prepared) = wow_world_social::prepare_unlock_guild_vault_tab_like_cpp(
            host.hub_ref(),
            player_guid,
            tab_index,
            player_money,
            now_unix,
        ) else {
            continue;
        };

        // COMMIT fence: persist `guild_bank_tab` + `guild_bank_eventlog` with zero locks held.
        // On `DefinitelyRolledBack` or `CommitOutcomeUnknown`, do NOT mutate GuildRegistry,
        // do NOT deduct copper, and do NOT broadcast `SMSG_GUILD_EVENT_TAB_ADDED`.
        if !wow_world_social::commit_unlock_guild_vault_tab_like_cpp(host.hub_ref(), &prepared)
            .await
        {
            warn!(
                guild_id = prepared.guild_id,
                tab_id = prepared.tab_id,
                "UnlockGuildVaultTab persistence did not commit; suppressing in-memory tab unlock and broadcast"
            );
            continue;
        }

        if prepared.price_copper > 0 {
            let cost = prepared.price_copper;
            let deducted = host
                .mutate_and_persist_player_gold_exclusive_like_cpp(|old_money| {
                    old_money.saturating_sub(cost)
                })
                .await;
            if deducted.is_none() {
                warn!(
                    guild_id = prepared.guild_id,
                    tab_id = prepared.tab_id,
                    cost,
                    "UnlockGuildVaultTab gold deduction failed after guild tab commit"
                );
                continue;
            }
        }

        let _ = wow_world_social::apply_and_broadcast_unlocked_guild_vault_tab_like_cpp(
            host.hub_ref(),
            player_guid,
            prepared.tab_id,
            now_unix,
        );
    }
}
