// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.144 outer session consumers for remaining ready Batch 6–7 deferred
//! spell signals (`L3` / `#48`), invoked by `deferred_signals.rs` strictly outside
//! `MapManager` and batch-signal queue locks:
//! - Batch 6: `CreateHeirloomItem` (`222`, `SpellEffects.cpp:5431-5446`),
//!   `RechargeItem` (`66`, `SpellEffects.cpp:5191-5211`),
//!   `CreateRandomItem` (`59`, `SpellEffects.cpp:1427-1439`),
//!   `SkinPlayerCorpse` (`116`, `SpellEffects.cpp:4631-4650` -> `Player::RemovedInsignia`
//!   `Player.cpp:8666-8690` corpse-to-bones + `CORPSE_DYNFLAG_LOOTABLE`; `LOOT_INSIGNIA`
//!   loot-window delivery stays documented as a loot-ops follow-up),
//!   `LaunchQuestChoice` (`205`, `SpellEffects.cpp:5527-5536` -> `Player::SendPlayerChoice`
//!   in P2.145).
//! - Batch 7: `SummonChangeItem` (`34`, `SpellEffects.cpp:1680-1731`),
//!   `SummonTransDoor` (`50`, `SpellEffects.cpp:4384-4447` with `SPELL_AURA_OVERRIDE_SUMMONED_OBJECT` `258`),
//!   `CreateConversation` / `CreatePrivateConversation` (`219` / `267`,
//!   `SpellEffects.cpp:5419-5429, 5787-5796`, `Conversation.cpp:109-245`).
//!
//! Bounded signals (`UnlockGuildVaultTab` `173`, `CreateSceneObject` `196`,
//! `CreatePersonalSceneObject` `197`, `CreateTraitTreeConfig` `303`,
//! `ChangeActiveCombatTraitConfig` `304`) return `false` so the caller re-queues them
//! untouched for outer owners.

use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{LazyLock, Mutex};

use wow_constants::item::EnchantmentSlot;
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::spell::aura_types::SPELL_AURA_OVERRIDE_SUMMONED_OBJECT;
use wow_data::{
    CONVERSATION_FLAG_ALLOW_WITHOUT_SPAWNED_ACTOR_LIKE_CPP, ConversationActorDataLikeCpp,
    spell_duration_ms_like_cpp,
};
use wow_entities::{
    CORPSE_DYNFLAG_LOOTABLE, Conversation, ConversationActorType, ConversationLine,
    GAMEOBJECT_TYPE_RITUAL, Item, MapObjectRecord, PlayerInventoryItem, SpellCastMetadata,
};
use wow_packet::packets::item::{ItemInstance, ItemPushResult, ItemPushResultDisplayType};
use wow_packet::packets::spell::SpellTargetData;
use wow_world_core::session::connection_identity::unix_now;
use wow_world_core::session::{
    ConversationScriptEventKindLikeCpp, ConversationScriptEventLikeCpp,
    global_conversation_script_registry_like_cpp,
    is_conversation_line_condition_met_for_player_like_cpp,
};
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;

use super::SpellExecutionHostLikeCpp;
use super::profession_effects::apply_create_item_effect_like_cpp;
use super::wotlk_effects_batch6::SpellBatch6SignalLikeCpp;
use super::wotlk_effects_batch7::SpellBatch7SignalLikeCpp;

/// C++ `SPELL_ATTR0_IS_TRADESKILL` (`SharedDefines.h:436`).
const SPELL_ATTR0_IS_TRADESKILL_LIKE_CPP: u32 = 0x0000_0020;
/// C++ `INVENTORY_SLOT_BAG_0` (`Player.h`).
const INVENTORY_SLOT_BAG_0: u8 = 255;
/// C++ `AREA_WINTERGRASP` (`Player.cpp:8700`, `BattlefieldWG.h`).
const AREA_WINTERGRASP_LIKE_CPP: u32 = 4197;
/// C++ `MAX_ITEM_PROTO_SPELLS` (`ItemTemplate.h`).
const MAX_ITEM_SPELL_CHARGES_SLOTS: usize = 5;
const TOTAL_LOCALES_LIKE_CPP: usize = 12;
const LOCALE_NONE_LIKE_CPP: usize = 9;

/// Non-colliding counter range for spell-created runtime conversations.
static SPELL_CONVERSATION_COUNTER: AtomicI64 = AtomicI64::new(0x5200_0000);

/// Pending `LOOT_INSIGNIA` payload enqueued by `consume_skin_player_corpse_like_cpp`
/// (`Player::RemovedInsignia`, `Player.cpp:8689-8707`) for the outer `wow-world-application`
/// post-cast loot consumer (`L3`/`L12` / `#48`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PendingInsigniaLootLikeCpp {
    pub bones_guid: ObjectGuid,
    pub victim_level: u8,
    pub map_id: u16,
    pub zone_id: u32,
}

static PENDING_INSIGNIA_LOOTS_LIKE_CPP: LazyLock<
    Mutex<HashMap<ObjectGuid, Vec<PendingInsigniaLootLikeCpp>>>,
> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// Take all pending `LOOT_INSIGNIA` records produced for `looter_guid` during the
/// preceding spell cast.
pub fn take_pending_insignia_loots_like_cpp(
    looter_guid: ObjectGuid,
) -> Vec<PendingInsigniaLootLikeCpp> {
    PENDING_INSIGNIA_LOOTS_LIKE_CPP
        .lock()
        .ok()
        .and_then(|mut map| map.remove(&looter_guid))
        .unwrap_or_default()
}

fn enqueue_pending_insignia_loot_like_cpp(
    looter_guid: ObjectGuid,
    record: PendingInsigniaLootLikeCpp,
) {
    if let Ok(mut map) = PENDING_INSIGNIA_LOOTS_LIKE_CPP.lock() {
        map.entry(looter_guid).or_default().push(record);
    }
}

fn next_spell_conversation_low_guid() -> i64 {
    SPELL_CONVERSATION_COUNTER.fetch_add(1, Ordering::Relaxed)
}

/// Consume ready Batch 6 item/loot/corpse signals. Returns `true` if handled, `false` to re-queue.
#[allow(clippy::too_many_arguments)]
pub(super) async fn consume_batch6_item_world_signal_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    item_guid_generator: &ObjectGuidGenerator,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
    caster_guid: ObjectGuid,
    player_guid: ObjectGuid,
    signal: SpellBatch6SignalLikeCpp,
) -> bool {
    match signal {
        SpellBatch6SignalLikeCpp::CreateHeirloomItem { item_entry } => {
            let owned = host
                .core()
                .with_owned_player_like_cpp(|player| {
                    player
                        .gameplay_state()
                        .collections
                        .heirlooms_like_cpp()
                        .contains_key(&item_entry)
                        || player.heirlooms_like_cpp().contains(&(item_entry as i32))
                })
                .unwrap_or(false);
            if owned && let Ok(entry_i32) = i32::try_from(item_entry) {
                apply_create_item_effect_like_cpp(
                    host,
                    item_guid_generator,
                    0,
                    entry_i32,
                    1,
                    caster_guid,
                    player_guid,
                    player_guid,
                );
            }
            true
        }
        SpellBatch6SignalLikeCpp::RechargeItem {
            item_entry,
            target_guid,
            ..
        } => {
            if target_guid != player_guid && !target_guid.is_empty() {
                return true;
            }
            let charge_slots: Vec<(usize, i32)> = host
                .hub_ref()
                .catalogs
                .items
                .effect_store
                .as_deref()
                .map(|store| {
                    store
                        .item_effects_for_item_id_like_cpp(item_entry)
                        .into_iter()
                        .filter_map(|eff| {
                            let slot = usize::try_from(eff.legacy_slot_index).ok()?;
                            (slot < MAX_ITEM_SPELL_CHARGES_SLOTS)
                                .then_some((slot, i32::from(eff.charges)))
                        })
                        .collect()
                })
                .unwrap_or_default();
            if !charge_slots.is_empty() {
                let _ = host.core().mutate_canonical_player_like_cpp(|player| {
                    let inv = player.inventory_runtime_mut_like_cpp();
                    let found_guid = inv
                        .inventory_items()
                        .values()
                        .find(|rec| rec.entry_id == item_entry)
                        .map(|rec| rec.guid)
                        .or_else(|| {
                            inv.item_objects()
                                .iter()
                                .find(|(_, obj)| obj.object().entry() == item_entry)
                                .map(|(guid, _)| *guid)
                        });
                    if let Some(guid) = found_guid
                        && let Some(item) = inv.item_objects_mut().get_mut(&guid)
                    {
                        for &(slot, charges) in &charge_slots {
                            item.set_spell_charges(slot, charges);
                        }
                    }
                });
            }
            true
        }
        SpellBatch6SignalLikeCpp::CreateRandomItem {
            spell_id,
            target_guid,
        } => {
            if target_guid != player_guid && !target_guid.is_empty() {
                return true;
            }
            let Ok(spell_id_u32) = u32::try_from(spell_id) else {
                return true;
            };
            let is_tradeskill = host.core().spell_has_attribute_with_stores_like_cpp(
                host.hub_ref().catalogs.spell_store().map(AsRef::as_ref),
                host.hub_ref()
                    .catalogs
                    .difficulty_store()
                    .map(AsRef::as_ref),
                spell_id,
                0,
                SPELL_ATTR0_IS_TRADESKILL_LIKE_CPP,
            );
            let rolled = host
                .hub_ref()
                .catalogs
                .roll_spell_loot_items_like_cpp(spell_id_u32, is_tradeskill);
            for (item_entry, count) in rolled {
                if let Ok(entry_i32) = i32::try_from(item_entry) {
                    apply_create_item_effect_like_cpp(
                        host,
                        item_guid_generator,
                        spell_id,
                        entry_i32,
                        count.min(i32::MAX as u32) as i32,
                        caster_guid,
                        player_guid,
                        player_guid,
                    );
                }
            }
            true
        }
        SpellBatch6SignalLikeCpp::SkinPlayerCorpse { target_guid, .. } => {
            consume_skin_player_corpse_like_cpp(
                host,
                creature_spawn_catalogs,
                player_guid,
                target_guid,
            )
            .await;
            true
        }
        SpellBatch6SignalLikeCpp::LaunchQuestChoice {
            choice_id,
            sender_guid,
        } => {
            if let Ok(choice_id_i32) = i32::try_from(choice_id) {
                let effective_sender = if sender_guid.is_empty() {
                    caster_guid
                } else {
                    sender_guid
                };
                let _ = wow_world_core::session::send_player_choice_for_hub_like_cpp(
                    host.hub_ref(),
                    effective_sender,
                    player_guid,
                    choice_id_i32,
                );
            }
            true
        }
        _ => false,
    }
}

/// Consume ready Batch 7 item-replace/TransDoor/Conversation signals. Returns `true` if handled.
#[allow(clippy::too_many_arguments)]
pub(super) async fn consume_batch7_item_world_signal_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    item_guid_generator: &ObjectGuidGenerator,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
    caster_guid: ObjectGuid,
    target_data: &SpellTargetData,
    metadata: SpellCastMetadata,
    player_guid: ObjectGuid,
    signal: SpellBatch7SignalLikeCpp,
) -> bool {
    match signal {
        SpellBatch7SignalLikeCpp::SummonChangeItem { item_entry, .. } => {
            consume_summon_change_item_like_cpp(
                host,
                item_guid_generator,
                caster_guid,
                metadata.cast_item_guid,
                player_guid,
                item_entry,
            );
            true
        }
        SpellBatch7SignalLikeCpp::SummonTransDoor {
            spell_id,
            gameobject_entry,
        } => {
            consume_summon_trans_door_like_cpp(
                host,
                creature_spawn_catalogs,
                caster_guid,
                target_data,
                spell_id,
                gameobject_entry,
            )
            .await;
            true
        }
        SpellBatch7SignalLikeCpp::CreateConversation {
            conversation_id,
            private_owner,
            ..
        } => {
            consume_create_conversation_like_cpp(
                host,
                creature_spawn_catalogs,
                target_data,
                player_guid,
                conversation_id,
                private_owner,
            )
            .await;
            true
        }
        _ => false,
    }
}

/// C++ `Spell::EffectSkinPlayerCorpse` (`SpellEffects.cpp:4631-4650`) ->
/// `Player::RemovedInsignia` (`Player.cpp:8666-8690`): in Battleground or Wintergrasp,
/// converts a dead enemy/other player's corpse into lootable bones (`CORPSE_DYNFLAG_LOOTABLE`)
/// and triggers visibility refresh outside `MapManager`.
async fn consume_skin_player_corpse_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
    player_guid: ObjectGuid,
    target_guid: ObjectGuid,
) {
    let Some(handle) = host.core().player_handle_like_cpp else {
        return;
    };
    let Some(manager_lock) = host.core().canonical_map_manager.clone() else {
        return;
    };
    let current_map_id = host.core().current_map_id;
    let is_bg_map = host
        .hub_ref()
        .catalogs
        .maps
        .store
        .as_deref()
        .and_then(|s| s.get(u32::from(current_map_id)))
        .is_some_and(|e| e.instance_type == wow_data::map::MAP_BATTLEGROUND);
    let now = unix_now();

    let converted = {
        let Ok(mut mgr) = manager_lock.lock() else {
            return;
        };
        let Some(wow_map::PlayerResidenceLikeCpp::Active(key)) =
            mgr.player_residence_like_cpp(handle)
        else {
            return;
        };
        let Some(map_entry) = mgr.find_map_mut(key.map_id, key.instance_id) else {
            return;
        };
        let map = map_entry.map_mut();
        let owner_guid = if target_guid.is_corpse() {
            map.get_typed_corpse(target_guid).map(|c| c.data().owner)
        } else if target_guid.is_player() {
            Some(target_guid)
        } else {
            None
        };
        let Some(owner_guid) = owner_guid.filter(|g| !g.is_empty() && *g != player_guid) else {
            return;
        };
        let (target_dead_or_absent, in_wintergrasp, victim_level, victim_zone_id) =
            match map.get_typed_player(owner_guid) {
                Some(p) => (
                    !p.unit().is_alive(),
                    p.gameplay_state().world_local.area_id_like_cpp() == AREA_WINTERGRASP_LIKE_CPP
                        || p.gameplay_state().world_local.zone_id_like_cpp()
                            == AREA_WINTERGRASP_LIKE_CPP,
                    p.unit().data().level.clamp(1, i32::from(u8::MAX)) as u8,
                    p.gameplay_state().world_local.zone_id_like_cpp(),
                ),
                None => (true, false, 1, 0),
            };
        let (caster_in_wg, caster_zone_id) = map
            .get_typed_player(player_guid)
            .map(|p| {
                (
                    p.gameplay_state().world_local.area_id_like_cpp() == AREA_WINTERGRASP_LIKE_CPP
                        || p.gameplay_state().world_local.zone_id_like_cpp()
                            == AREA_WINTERGRASP_LIKE_CPP,
                    p.gameplay_state().world_local.zone_id_like_cpp(),
                )
            })
            .unwrap_or((false, 0));
        if !target_dead_or_absent || (!is_bg_map && !in_wintergrasp && !caster_in_wg) {
            return;
        }
        let effective_zone_id = if in_wintergrasp || caster_in_wg {
            AREA_WINTERGRASP_LIKE_CPP
        } else if victim_zone_id != 0 {
            victim_zone_id
        } else {
            caster_zone_id
        };
        let Some(outcome) = map.convert_corpse_to_bones_like_cpp(owner_guid, true, now) else {
            return;
        };
        if let Some(bones_guid) = outcome.bones_guid
            && let Some(bones) = map.get_typed_corpse_mut(bones_guid)
        {
            bones.set_corpse_dynamic_flag(CORPSE_DYNFLAG_LOOTABLE);
            Some(PendingInsigniaLootLikeCpp {
                bones_guid,
                victim_level,
                map_id: current_map_id,
                zone_id: effective_zone_id,
            })
        } else {
            None
        }
    };

    if let Some(pending) = converted {
        enqueue_pending_insignia_loot_like_cpp(player_guid, pending);
        crate::effect_session::notify_other_players_visibility_changed_like_cpp(host);
        host.force_update_visibility_with_catalogs_like_cpp(creature_spawn_catalogs)
            .await;
    }
}

/// C++ `Spell::EffectSummonChangeItem` (`SpellEffects.cpp:1680-1731`): replaces the cast item
/// in-place, preserving `EnhancementPermanent`/`EnhancementTemporary` and proportional durability
/// loss, and emits `SMSG_ITEM_PUSH_RESULT`.
fn consume_summon_change_item_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    item_guid_generator: &ObjectGuidGenerator,
    caster_guid: ObjectGuid,
    cast_item_guid: Option<ObjectGuid>,
    player_guid: ObjectGuid,
    new_entry: u32,
) {
    let Some(old_guid) = cast_item_guid.filter(|g| g.is_item()) else {
        return;
    };
    let inventory_type = host
        .hub_ref()
        .catalogs
        .item_storage_template(new_entry)
        .map(|tpl| tpl.inventory_type as u8);
    let new_max_dur = host
        .hub_ref()
        .catalogs
        .item_template_max_durability(new_entry);

    let replaced = host.core().mutate_canonical_player_like_cpp(|player| {
        let inv = player.inventory_runtime_mut_like_cpp();
        let Some(old_item) = inv.item_objects().get(&old_guid) else {
            return None;
        };
        if old_item.owner_guid() != player_guid {
            return None;
        }
        let old_slot = inv
            .inventory_items()
            .iter()
            .find(|(_, rec)| rec.guid == old_guid)
            .map(|(slot, _)| *slot)?;
        let perm = old_item.data().enchantments[EnchantmentSlot::EnhancementPermanent as usize];
        let temp = old_item.data().enchantments[EnchantmentSlot::EnhancementTemporary as usize];
        let old_dur = old_item.data().durability;
        let old_max_dur = old_item.data().max_durability;

        let db_guid = item_guid_generator.generate();
        let new_guid = ObjectGuid::create_item(player_guid.realm_id(), db_guid);
        let mut new_item = Item::new(0);
        new_item.object_mut().create(new_guid);
        new_item.object_mut().set_entry(new_entry);
        new_item.set_owner_guid(player_guid);
        new_item.set_contained_in(player_guid);
        new_item.set_creator(caster_guid);
        new_item.set_slot(old_slot);
        new_item.set_count(1);
        if perm.id != 0 {
            new_item.set_enchantment(
                EnchantmentSlot::EnhancementPermanent,
                perm.id,
                perm.duration,
                perm.charges,
            );
        }
        if temp.id != 0 {
            new_item.set_enchantment(
                EnchantmentSlot::EnhancementTemporary,
                temp.id,
                temp.duration,
                temp.charges,
            );
        }
        if new_max_dur > 0 {
            new_item.set_max_durability(new_max_dur);
            let next_dur = if old_max_dur > 0 && old_dur < old_max_dur {
                let loss_pct = 1.0 - (f64::from(old_dur) / f64::from(old_max_dur));
                let loss = (f64::from(new_max_dur) * loss_pct).round().max(0.0) as u32;
                new_max_dur.saturating_sub(loss)
            } else {
                new_max_dur
            };
            new_item.set_durability(next_dur);
        }

        let _ = inv.remove_item_from_slot_like_cpp(old_slot);
        let _ = inv.remove_item_object_like_cpp(old_guid);
        inv.store_item_object_like_cpp(new_item);
        inv.store_item_in_slot_like_cpp(
            old_slot,
            PlayerInventoryItem {
                guid: new_guid,
                entry_id: new_entry,
                db_guid: u64::try_from(db_guid).unwrap_or(0),
                inventory_type,
            },
        );
        let total_in_inv: i32 = inv
            .inventory_items()
            .values()
            .filter(|rec| rec.entry_id == new_entry)
            .map(|rec| {
                inv.item_objects()
                    .get(&rec.guid)
                    .map(|obj| obj.count())
                    .unwrap_or(1)
            })
            .fold(0u32, u32::saturating_add)
            .min(i32::MAX as u32) as i32;
        Some((old_slot, new_guid, total_in_inv))
    });

    if let Some(Some((slot, item_guid, quantity_in_inventory))) = replaced {
        host.send_packet(&ItemPushResult {
            player_guid,
            slot: INVENTORY_SLOT_BAG_0,
            slot_in_bag: i32::from(slot),
            item: ItemInstance {
                item_id: new_entry as i32,
                ..Default::default()
            },
            quantity: 1,
            quantity_in_inventory,
            item_guid,
            pushed: true,
            created: true,
            display_text: ItemPushResultDisplayType::Normal,
            ..Default::default()
        });
        if new_entry > 0 {
            let _ = host
                .hub_ref()
                .update_achievement_criteria_with_asset_like_cpp(
                    wow_world_core::session::CriteriaTypeLikeCpp::AcquireItem,
                    new_entry,
                    1,
                );
        }
    }
}

/// C++ `Spell::EffectTransmitted` (`SpellEffects.cpp:4384-4447`): applies
/// `SPELL_AURA_OVERRIDE_SUMMONED_OBJECT` (`258`), spawns the `GameObject`, inherits the
/// caster's `PhaseShift`, and triggers visibility refresh outside `MapManager`.
async fn consume_summon_trans_door_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
    caster_guid: ObjectGuid,
    target_data: &SpellTargetData,
    spell_id: i32,
    mut entry: u32,
) {
    if let Some(overrides) = host
        .hub_ref()
        .resolved_aura_effects_with_misc_values_by_spell_aura_type_like_cpp(
            SPELL_AURA_OVERRIDE_SUMMONED_OBJECT,
        )
    {
        for (misc1, misc2, _) in overrides {
            if u32::try_from(misc1).ok() == Some(entry)
                && let Ok(replacement) = u32::try_from(misc2)
                && replacement > 0
            {
                entry = replacement;
                break;
            }
        }
    }
    let Some(template) = host
        .hub_ref()
        .catalogs
        .gameobject_template_lifecycle_store_like_cpp
        .as_deref()
        .and_then(|store| store.get(entry))
        .cloned()
    else {
        return;
    };
    let spell_id_u32 = u32::try_from(spell_id).unwrap_or(0);
    let duration_index = host
        .hub_ref()
        .catalogs
        .spell_catalogs
        .spell_misc_store
        .as_deref()
        .and_then(|store| store.get_by_spell_id(spell_id_u32))
        .map(|m| u32::from(m.duration_index))
        .unwrap_or(0);
    let duration_ms = spell_duration_ms_like_cpp(
        duration_index,
        host.hub_ref()
            .catalogs
            .spell_catalogs
            .spell_duration_store
            .as_deref(),
    );
    let lifecycle_record = wow_data::gameobject_template_lifecycle_record_like_cpp(&template);
    let is_ritual = template.go_type == GAMEOBJECT_TYPE_RITUAL;
    let is_fishing_node = template.go_type == wow_entities::GAMEOBJECT_TYPE_FISHING_NODE;
    let now_unix = wow_world_core::session::connection_identity::unix_now();
    let dst_pos = target_data
        .dst_location
        .as_ref()
        .map(|loc| Position::new(loc.position.x, loc.position.y, loc.position.z, 0.0));

    let Some(handle) = host.core().player_handle_like_cpp else {
        return;
    };
    let Some(manager_lock) = host.core().canonical_map_manager.clone() else {
        return;
    };
    let spawned_bobber: Option<ObjectGuid> = {
        let Ok(mut mgr) = manager_lock.lock() else {
            return;
        };
        let Some(wow_map::PlayerResidenceLikeCpp::Active(key)) =
            mgr.player_residence_like_cpp(handle)
        else {
            return;
        };
        let Some(managed) = mgr.find_map_mut(key.map_id, key.instance_id) else {
            return;
        };
        let map = managed.map_mut();
        let Some((caster_pos, caster_phase)) = map.get_typed_player(caster_guid).map(|p| {
            (
                p.unit().world().position(),
                p.unit().world().phase_shift().clone(),
            )
        }) else {
            return;
        };
        let spawn_pos = if is_ritual {
            caster_pos
        } else {
            dst_pos
                .map(|d| Position::new(d.x, d.y, d.z, caster_pos.orientation))
                .unwrap_or(caster_pos)
        };
        let outcome = map.spell_effect_summon_object_wild_like_cpp(
            caster_guid,
            spell_id_u32,
            lifecycle_record,
            spawn_pos,
            duration_ms,
        );
        if let Some(go_guid) = outcome.guid {
            if let Some(go) = map.get_typed_game_object_mut(go_guid) {
                *go.world_mut().phase_shift_mut() = caster_phase;
            }
            if is_fishing_node {
                super::fishing_bobber_spawn::configure_spawned_fishing_bobber_like_cpp(
                    map,
                    caster_guid,
                    go_guid,
                    duration_ms,
                    now_unix,
                );
                Some(go_guid)
            } else {
                Some(ObjectGuid::EMPTY)
            }
        } else {
            None
        }
    };

    if let Some(bobber_or_empty) = spawned_bobber {
        if is_fishing_node && !bobber_or_empty.is_empty() {
            super::fishing_bobber_spawn::bind_fishing_bobber_channel_object_like_cpp(
                host,
                caster_guid,
                bobber_or_empty,
            );
        }
        crate::effect_session::notify_other_players_visibility_changed_like_cpp(host);
        host.force_update_visibility_with_catalogs_like_cpp(creature_spawn_catalogs)
            .await;
    }
}

/// C++ `Spell::EffectCreateConversation` (`219`, `SpellEffects.cpp:5419-5429`) and
/// `Spell::EffectCreatePrivateConversation` (`267`, `SpellEffects.cpp:5787-5796`).
async fn consume_create_conversation_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
    target_data: &SpellTargetData,
    player_guid: ObjectGuid,
    conversation_id: u32,
    private_owner: Option<ObjectGuid>,
) {
    let store = host
        .hub_ref()
        .catalogs
        .conversation_store
        .clone()
        .or_else(|| global_conversation_script_registry_like_cpp().conversation_store_like_cpp());
    let Some(store) = store else {
        return;
    };
    let Some(tpl) = store.get_template(conversation_id).cloned() else {
        return;
    };
    let Some(handle) = host.core().player_handle_like_cpp else {
        return;
    };
    let Some(manager_lock) = host.core().canonical_map_manager.clone() else {
        return;
    };
    let cond_store = host.hub_ref().catalogs.condition_store.clone();
    let area_store = host.hub_ref().catalogs.area_table_store.clone();
    let quest_store = host.hub_ref().catalogs.quests.store.clone();
    let dst_pos = target_data
        .dst_location
        .as_ref()
        .map(|loc| Position::new(loc.position.x, loc.position.y, loc.position.z, 0.0));

    let created_event = {
        let Ok(mut mgr) = manager_lock.lock() else {
            return;
        };
        let Some(wow_map::PlayerResidenceLikeCpp::Active(key)) =
            mgr.player_residence_like_cpp(handle)
        else {
            return;
        };
        let Some(managed) = mgr.find_map_mut(key.map_id, key.instance_id) else {
            return;
        };
        let map = managed.map_mut();
        let owner_for_phase = private_owner.unwrap_or(player_guid);
        let Some((base_pos, phase_shift)) = map
            .get_typed_player(owner_for_phase)
            .or_else(|| map.get_typed_player(player_guid))
            .map(|p| {
                (
                    p.unit().world().position(),
                    p.unit().world().phase_shift().clone(),
                )
            })
        else {
            return;
        };
        let spawn_pos = dst_pos
            .map(|d| Position::new(d.x, d.y, d.z, base_pos.orientation))
            .unwrap_or(base_pos);
        let map_id_u16 = key.map_id as u16;
        let conv_guid = ObjectGuid::create_world_object(
            HighGuid::Conversation,
            0,
            player_guid.realm_id(),
            map_id_u16,
            0,
            conversation_id,
            next_spell_conversation_low_guid(),
        );
        let mut conv = Conversation::new();
        conv.set_creator_guid(owner_for_phase);
        if let Some(priv_guid) = private_owner {
            conv.set_private_object_owner(priv_guid);
        }
        if conv
            .world_mut()
            .set_map(key.map_id, key.instance_id)
            .is_err()
        {
            return;
        }
        conv.world_mut().relocate(spawn_pos);
        conv.relocate_stationary_position(spawn_pos);
        conv.world_mut().object_mut().create(conv_guid);
        *conv.world_mut().phase_shift_mut() = phase_shift;
        conv.world_mut().object_mut().set_entry(conversation_id);
        conv.world_mut().object_mut().set_scale(1.0);
        conv.set_texture_kit_id(tpl.texture_kit_id);

        for actor in &tpl.actors {
            let idx = actor.index as usize;
            match actor.data {
                ConversationActorDataLikeCpp::WorldObject { spawn_id } => {
                    let mut best_fit = None;
                    for c_guid in map.creature_spawn_id_store_guids_like_cpp(spawn_id) {
                        if let Some(creature) = map.get_typed_creature(c_guid) {
                            best_fit = Some(c_guid);
                            if creature
                                .unit()
                                .world()
                                .phase_shift()
                                .personal_guid_like_cpp()
                                == owner_for_phase
                            {
                                break;
                            }
                        }
                    }
                    if let Some(actor_guid) = best_fit {
                        conv.add_actor_world_object(actor.id, idx, actor_guid);
                    }
                }
                ConversationActorDataLikeCpp::NoObject {
                    creature_id,
                    creature_display_info_id,
                } => {
                    conv.add_actor_creature(
                        actor.id,
                        idx,
                        ConversationActorType::WorldObject,
                        creature_id,
                        creature_display_info_id,
                    );
                }
                ConversationActorDataLikeCpp::ActivePlayer => {
                    conv.add_actor_world_object(
                        actor.id,
                        idx,
                        ObjectGuid::create_player(player_guid.realm_id(), -1),
                    );
                }
                ConversationActorDataLikeCpp::TalkingHead {
                    creature_id,
                    creature_display_info_id,
                } => {
                    conv.add_actor_creature(
                        actor.id,
                        idx,
                        ConversationActorType::TalkingHead,
                        creature_id,
                        creature_display_info_id,
                    );
                }
            }
        }

        let creator_player = map
            .get_typed_player(owner_for_phase)
            .or_else(|| map.get_typed_player(player_guid));
        let creator_pet_type = creator_player
            .and_then(|p| p.gameplay_state().pet_guid)
            .and_then(|pg| map.get_typed_pet(pg))
            .map(|pet| pet.pet_type() as u32);
        let mut last_end = [0i32; TOTAL_LOCALES_LIKE_CPP];
        let mut lines = Vec::with_capacity(tpl.lines.len());
        for line in &tpl.lines {
            let Some(db2) = store.get_db2_line(line.id) else {
                continue;
            };
            if !creator_player.is_some_and(|p| {
                is_conversation_line_condition_met_for_player_like_cpp(
                    cond_store.as_deref(),
                    area_store.as_deref(),
                    quest_store.as_deref(),
                    line.id,
                    p,
                    creator_pet_type,
                )
            }) {
                continue;
            }
            let mut start_default = 0u32;
            for (locale, slot_end) in last_end.iter_mut().enumerate() {
                if locale == LOCALE_NONE_LIKE_CPP {
                    continue;
                }
                conv.set_line_start_time(locale as u8, line.id as i32, *slot_end);
                if locale == 0 {
                    start_default = (*slot_end).max(0) as u32;
                }
                *slot_end = slot_end.saturating_add(db2.additional_duration_ms);
            }
            lines.push(ConversationLine {
                conversation_line_id: line.id as i32,
                start_time: start_default,
                ui_camera_id: line.ui_camera_id as i32,
                actor_index: line.actor_idx,
                flags: line.flags,
            });
        }
        for (locale, &end_ms) in last_end.iter().enumerate() {
            conv.set_last_line_end_time_for_locale(locale, end_ms);
        }
        conv.set_lines(lines);
        conv.finalize_duration_from_last_line_end_times();
        conv.set_script_name(tpl.script_name.clone());

        if tpl.flags & CONVERSATION_FLAG_ALLOW_WITHOUT_SPAWNED_ACTOR_LIKE_CPP == 0 {
            let missing = conv.data().lines.iter().any(|line| {
                conv.data()
                    .actors
                    .get(usize::from(line.actor_index))
                    .is_none_or(|a| a.creature_id == 0 && a.actor_guid.is_empty())
            });
            if missing {
                return;
            }
        }

        let Ok(record) = MapObjectRecord::new_conversation(conv) else {
            return;
        };
        if map.add_map_object_record_to_map_like_cpp(record).is_err() {
            return;
        }
        Some((conv_guid, map_id_u16, key.instance_id, owner_for_phase))
    };

    if let Some((conv_guid, map_id_u16, instance_id, actor_guid)) = created_event {
        if !tpl.script_name.is_empty() {
            let reg = global_conversation_script_registry_like_cpp();
            let base = ConversationScriptEventLikeCpp {
                kind: ConversationScriptEventKindLikeCpp::Create,
                script_name: tpl.script_name.clone(),
                conversation_guid: conv_guid,
                conversation_id,
                map_id: map_id_u16,
                instance_id,
                actor_guid: Some(actor_guid),
                line_id: None,
            };
            let _ = reg.dispatch_like_cpp(&base);
            let _ = reg.dispatch_like_cpp(&ConversationScriptEventLikeCpp {
                kind: ConversationScriptEventKindLikeCpp::Start,
                ..base
            });
        }
        crate::effect_session::notify_other_players_visibility_changed_like_cpp(host);
        host.force_update_visibility_with_catalogs_like_cpp(creature_spawn_catalogs)
            .await;
    }
}
