// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Narrow canonical owner for a full Player save snapshot and its acknowledgement.
//!
//! The map-manager guard is used only while producing owned values or applying
//! the incarnation-bound acknowledgement. No Player, map guard or callback
//! crosses this module boundary.

use std::collections::HashSet;
use std::time::Instant;

use wow_entities::{
    Player, PlayerEquipmentSetTypeLikeCpp as EntitiesPlayerEquipmentSetTypeLikeCpp,
    PlayerEquipmentSetUpdateStateLikeCpp, PlayerSpellLoadState, PlayerTraitConfigSaveState,
    PlayerTraitConfigState,
};
use wow_map::PlayerHandle;
use wow_persistence::{
    PlayerActionButtonSaveLikeCpp, PlayerActionButtonsSaveLikeCpp,
    PlayerCharacterCommittedGroupsLikeCpp, PlayerCharacterSaveRequestLikeCpp,
    PlayerCharacterSnapshotSaveLikeCpp, PlayerCufProfileSaveLikeCpp,
    PlayerCufProfileSlotSaveLikeCpp, PlayerEquipmentSetSaveLikeCpp, PlayerEquipmentSetStateLikeCpp,
    PlayerEquipmentSetTypeLikeCpp, PlayerFallbackSpellSaveLikeCpp, PlayerGlyphSaveLikeCpp,
    PlayerInstanceLockTimeSaveLikeCpp, PlayerPlayedTimeSaveLikeCpp, PlayerPositionSaveLikeCpp,
    PlayerReputationSaveLikeCpp, PlayerSkillSaveLikeCpp, PlayerSpellChargeSaveLikeCpp,
    PlayerSpellCooldownSaveLikeCpp, PlayerSpellSaveGroupLikeCpp, PlayerSpellSaveLikeCpp,
    PlayerSpellStateLikeCpp, PlayerTalentSaveLikeCpp, PlayerTraitConfigSaveMutationLikeCpp,
    PlayerTraitEntrySaveLikeCpp, PlayerTutorialsSaveLikeCpp, PlayerVoidStorageSaveLikeCpp,
    PlayerVoidStorageSlotSaveLikeCpp,
};

#[cfg(any(test, feature = "test-fixtures"))]
use crate::session::persistence_capabilities::CharacterPowerSnapshotLikeCpp;
use crate::session::persistence_capabilities::{
    PlayerSaveToDbSnapshotLikeCpp, character_power_snapshot_values_like_cpp,
    loaded_character_power_snapshot_like_cpp,
};
use crate::session::{RepresentedPlayerSkillStateLikeCpp, SessionCore};

mod currency;
mod general_auras;
mod ghost_wisp;
#[path = "player_save_owner/inventory.rs"]
mod item_capture;
mod quest_status;
mod request_builder;
mod resurrection_sickness;

use self::request_builder::{player_save_header_like_cpp, request};

/// Lifecycle-owned values that join the canonical Player projection in one save request.
pub struct PlayerSaveSessionInputsLikeCpp<'a> {
    now_unix_secs: i64,
    tutorials_changed: &'a bool,
    tutorials_loaded_coherently: &'a bool,
    tutorials: &'a [u32; 8],
    tutorials_loaded_from_db: &'a bool,
    login_time: &'a Option<Instant>,
    total_played_time: &'a u32,
    level_played_time: &'a u32,
}

impl<'a> PlayerSaveSessionInputsLikeCpp<'a> {
    pub fn new_like_cpp(
        now_unix_secs: i64,
        tutorials_changed: &'a bool,
        tutorials_loaded_coherently: &'a bool,
        tutorials: &'a [u32; 8],
        tutorials_loaded_from_db: &'a bool,
        login_time: &'a Option<Instant>,
        total_played_time: &'a u32,
        level_played_time: &'a u32,
    ) -> Self {
        Self {
            now_unix_secs,
            tutorials_changed,
            tutorials_loaded_coherently,
            tutorials,
            tutorials_loaded_from_db,
            login_time,
            total_played_time,
            level_played_time,
        }
    }
}

/// Owned request and receipt captured from one canonical Player incarnation.
pub struct CapturedPlayerSaveLikeCpp {
    request: PlayerCharacterSaveRequestLikeCpp,
    header: PlayerSaveToDbSnapshotLikeCpp,
    receipt: PlayerSaveReceiptLikeCpp,
}

impl CapturedPlayerSaveLikeCpp {
    pub fn into_parts_like_cpp(
        self,
    ) -> (
        PlayerCharacterSaveRequestLikeCpp,
        PlayerSaveToDbSnapshotLikeCpp,
        PlayerSaveReceiptLikeCpp,
    ) {
        (self.request, self.header, self.receipt)
    }
}

/// Opaque, single-use acknowledgement data for the captured Player incarnation.
pub struct PlayerSaveReceiptLikeCpp {
    handle: PlayerHandle,
    owner: wow_entities::PlayerSaveAcknowledgementLikeCpp,
    expected: PlayerCharacterCommittedGroupsLikeCpp,
    resurrection_inventory_covered: bool,
    tutorials: Option<PlayerTutorialsSaveLikeCpp>,
    saved_trait_configs: Vec<(i32, PlayerTraitConfigState)>,
}

/// Session-owned tutorial work to publish after canonical Player acknowledgement.
pub struct AcknowledgedPlayerSaveLikeCpp {
    pub groups: PlayerCharacterCommittedGroupsLikeCpp,
    pub tutorials: Option<PlayerTutorialsSaveLikeCpp>,
}

/// Read-only canonical Player-save capture and acknowledgement capability.
pub struct PlayerSaveOwnerAccessLikeCpp<'a> {
    core: &'a SessionCore,
    talent_store: Option<&'a wow_data::TalentStore>,
    spell_store: Option<&'a wow_data::SpellStore>,
    chr_races_store: Option<&'a wow_data::character_progression::ChrRacesStore>,
    difficulty_store: Option<&'a wow_data::DifficultyStore>,
    item_effect_store: Option<&'a wow_data::ItemEffectStore>,
    enchantment_store: Option<&'a wow_data::SpellItemEnchantmentStore>,
    currency_types_store: Option<&'a wow_data::CurrencyTypesStore>,
    quest_store: Option<&'a wow_data::quest::QuestStore>,
    quest_status_keep_abandoned: Option<bool>,
}

impl<'a> PlayerSaveOwnerAccessLikeCpp<'a> {
    pub fn new_like_cpp(
        core: &'a SessionCore,
        talent_store: Option<&'a wow_data::TalentStore>,
        spell_store: Option<&'a wow_data::SpellStore>,
        chr_races_store: Option<&'a wow_data::character_progression::ChrRacesStore>,
        difficulty_store: Option<&'a wow_data::DifficultyStore>,
        item_effect_store: Option<&'a wow_data::ItemEffectStore>,
        enchantment_store: Option<&'a wow_data::SpellItemEnchantmentStore>,
        currency_types_store: Option<&'a wow_data::CurrencyTypesStore>,
        quest_store: Option<&'a wow_data::quest::QuestStore>,
        quest_status_keep_abandoned: Option<bool>,
    ) -> Self {
        Self {
            core,
            talent_store,
            spell_store,
            chr_races_store,
            difficulty_store,
            item_effect_store,
            enchantment_store,
            currency_types_store,
            quest_store,
            quest_status_keep_abandoned,
        }
    }

    pub fn capture_like_cpp(
        &self,
        inputs: PlayerSaveSessionInputsLikeCpp<'_>,
    ) -> Option<CapturedPlayerSaveLikeCpp> {
        let handle = self.core.player_handle_like_cpp?;
        if self.core.player_guid()? != handle.guid() {
            return None;
        }
        let manager = self.core.canonical_map_manager.as_ref()?.lock().ok()?;
        manager.player_residence_like_cpp(handle)?;
        manager.with_player_like_cpp(handle, |player| {
            if player.has_unresolved_native_death_operation() {
                return None;
            }
            let teleport = player.teleport_state_like_cpp();
            if player
                .resurrection_state_like_cpp()
                .delayed_after_teleport
                .is_some_and(|continuation| {
                    continuation.phase != wow_entities::PlayerResurrectionPhase::SavingPlayer
                })
            {
                return None;
            }
            if teleport.post_add.is_some()
                || (teleport.far_pending
                    && teleport.recovery != wow_entities::PlayerTransferRecovery::Terminal)
            {
                return None;
            }
            let header = player_save_header_like_cpp(player);
            if teleport.recovery == wow_entities::PlayerTransferRecovery::Terminal {
                let world = player.unit().world();
                if !world.position().is_valid_map_coord_like_cpp()
                    || u32::from(header.map_id) != world.map_id()
                    || header.instance_id != world.instance_id()
                    || header.position != world.position()
                {
                    return None;
                }
            }
            let quest_status_capture = quest_status::capture_like_cpp(
                player,
                self.quest_store,
                self.quest_status_keep_abandoned,
            )?;
            let quest_status_acknowledgement = quest_status_capture.acknowledgement_projection;
            let request = request(
                self.core,
                self.talent_store,
                self.spell_store,
                self.chr_races_store,
                self.difficulty_store,
                self.item_effect_store,
                self.enchantment_store,
                self.currency_types_store,
                quest_status_capture.requests,
                player,
                &header,
                &inputs,
            )?;
            let saved_item_ids = request
                .inventory_items
                .as_ref()
                .map(|items| {
                    items
                        .iter()
                        .map(|item| item.item_guid)
                        .collect::<HashSet<_>>()
                })
                .unwrap_or_default();
            let saved_item_guids = player
                .inventory_runtime_like_cpp()
                .item_objects()
                .keys()
                .filter(|guid| saved_item_ids.contains(&(guid.counter() as u64)))
                .copied()
                .collect::<Vec<_>>();
            let saved_currency_ids = request
                .currencies
                .as_ref()
                .map(|currencies| {
                    currencies
                        .rows
                        .iter()
                        .map(|row| u32::from(row.currency_id))
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            let saved_trait_configs = player
                .spell_runtime_like_cpp()
                .trait_config_rows_like_cpp()
                .iter()
                .filter(|(_, row)| match row.save_state {
                    PlayerTraitConfigSaveState::Changed => row.details.is_some(),
                    PlayerTraitConfigSaveState::Removed => true,
                    PlayerTraitConfigSaveState::Unchanged => false,
                })
                .map(|(id, row)| (*id, row.clone()))
                .collect::<Vec<_>>();
            Some(CapturedPlayerSaveLikeCpp {
                receipt: PlayerSaveReceiptLikeCpp {
                    handle,
                    resurrection_inventory_covered: item_capture::resurrection_inventory_covered(
                        player,
                        request.inventory_items.as_deref(),
                        request.item_durability.as_deref(),
                        self.item_effect_store,
                    ),
                    owner: player.capture_save_acknowledgement_with_quest_status_like_cpp(
                        &saved_item_guids,
                        &saved_currency_ids,
                        &quest_status_acknowledgement,
                    ),
                    expected: request.committed_groups_like_cpp(),
                    tutorials: request.tutorials.clone(),
                    saved_trait_configs,
                },
                request,
                header,
            })
        })?
    }

    /// Resolve the selected session owner without exposing the Player handle.
    pub fn player_guid_like_cpp(&self) -> Option<wow_core::ObjectGuid> {
        self.core.player_guid()
    }

    /// Account identity used by the save-operation diagnostics.
    pub fn account_id_like_cpp(&self) -> u32 {
        self.core.account_id
    }

    /// Borrow the established money owner for the save's pre-capture phases.
    pub fn inventory_access_like_cpp(&self) -> crate::session::OwnedInventoryAccessLikeCpp<'_> {
        self.core.owned_inventory_access_like_cpp()
    }

    /// Borrow the existing session packet channel for ordered save-side effects.
    pub fn packet_publication_access_like_cpp(
        &self,
    ) -> crate::session::PacketPublicationAccessLikeCpp<'_> {
        self.core.packet_publication_access_like_cpp()
    }

    pub fn header_like_cpp(core: &SessionCore) -> Option<PlayerSaveToDbSnapshotLikeCpp> {
        let handle = core.player_handle_like_cpp?;
        if core.player_guid()? != handle.guid() {
            return None;
        }
        let manager = core.canonical_map_manager.as_ref()?.lock().ok()?;
        manager.player_residence_like_cpp(handle)?;
        manager.with_player_like_cpp(handle, player_save_header_like_cpp)
    }

    /// Resolve the legacy ownerless test fixture's canonical map projection without
    /// exposing a Player or map-manager guard to the World test adapter.
    #[cfg(any(test, feature = "test-fixtures"))]
    pub fn fixture_canonical_header_like_cpp(
        core: &SessionCore,
        guid: wow_core::ObjectGuid,
        level: u8,
        xp: u32,
        money: u64,
        powers: CharacterPowerSnapshotLikeCpp,
        pending_teleport_destination: Option<(u16, wow_core::Position)>,
    ) -> Option<PlayerSaveToDbSnapshotLikeCpp> {
        let manager = core.canonical_map_manager.as_ref()?.lock().ok()?;
        let mut snapshot = None;
        manager.do_for_all_maps(|managed| {
            if snapshot.is_some() {
                return;
            }
            let Some(player) = managed.map().get_typed_player(guid) else {
                return;
            };
            let (map_id, instance_id, position) =
                if let Some((map_id, position)) = pending_teleport_destination {
                    (map_id, 0, position)
                } else {
                    (
                        core.player_map_id_like_cpp(),
                        managed.instance_id(),
                        player.unit().world().position(),
                    )
                };
            let max_health = player
                .unit()
                .data()
                .max_health
                .max(1)
                .min(u64::from(u32::MAX)) as u32;
            let canonical_health = player.unit().data().health.min(u64::from(u32::MAX)) as u32;
            snapshot = Some(PlayerSaveToDbSnapshotLikeCpp {
                guid,
                map_id,
                instance_id,
                position,
                level,
                xp,
                money,
                health: canonical_health,
                max_health,
                powers,
            });
        });
        snapshot
    }

    pub fn acknowledge_like_cpp(
        core: &SessionCore,
        receipt: PlayerSaveReceiptLikeCpp,
        committed: &PlayerCharacterCommittedGroupsLikeCpp,
    ) -> Option<AcknowledgedPlayerSaveLikeCpp> {
        let expected = receipt.expected;
        let groups = PlayerCharacterCommittedGroupsLikeCpp {
            player_spells: expected.player_spells && committed.player_spells,
            fallback_player_spells: expected.fallback_player_spells
                && committed.fallback_player_spells,
            player_skills: expected.player_skills && committed.player_skills,
            equipment_sets: expected.equipment_sets && committed.equipment_sets,
            tutorials_changed: expected.tutorials_changed && committed.tutorials_changed,
            tutorials_insert: expected.tutorials_insert && committed.tutorials_insert,
            reputation: expected.reputation && committed.reputation,
            inventory_items: expected.inventory_items && committed.inventory_items,
            currencies: expected.currencies && committed.currencies,
            quest_statuses: expected.quest_statuses && committed.quest_statuses,
            trait_configs: expected.trait_configs && committed.trait_configs,
        };
        let handle = receipt.handle;
        if core.player_handle_like_cpp != Some(handle) || core.player_guid() != Some(handle.guid())
        {
            return None;
        }
        let manager = core.canonical_map_manager.as_ref()?;
        let acknowledged = manager
            .lock()
            .ok()
            .and_then(|mut manager| {
                manager.with_player_mut_like_cpp(handle, |player| {
                    player.acknowledge_saved_projection_like_cpp(
                        receipt.owner,
                        wow_entities::PlayerSavedGroupsLikeCpp {
                            spells: groups.player_spells,
                            fallback_spells: groups.fallback_player_spells,
                            skills: groups.player_skills,
                            equipment: groups.equipment_sets,
                            reputations: groups.reputation,
                            inventory_items: groups.inventory_items,
                            resurrection_inventory_covered: receipt.resurrection_inventory_covered,
                            currencies: groups.currencies,
                            quest_statuses: groups.quest_statuses,
                        },
                    );
                    if groups.trait_configs {
                        let mut spell_runtime = player.spell_runtime_like_cpp().clone();
                        let complete = spell_runtime.trait_config_rows_complete_like_cpp();
                        let mut trait_rows = spell_runtime.trait_config_rows_like_cpp().clone();
                        let mut changed = false;
                        for (config_id, captured) in &receipt.saved_trait_configs {
                            if trait_rows.get(config_id) != Some(captured) {
                                continue;
                            }
                            match captured.save_state {
                                PlayerTraitConfigSaveState::Changed => {
                                    if let Some(row) = trait_rows.get_mut(config_id) {
                                        row.save_state = PlayerTraitConfigSaveState::Unchanged;
                                        changed = true;
                                    }
                                }
                                PlayerTraitConfigSaveState::Removed => {
                                    trait_rows.remove(config_id);
                                    changed = true;
                                }
                                PlayerTraitConfigSaveState::Unchanged => {}
                            }
                        }
                        if changed {
                            spell_runtime.replace_trait_config_rows_like_cpp(trait_rows, complete);
                            player.replace_spell_runtime_like_cpp(spell_runtime);
                        }
                    }
                })
            })
            .is_some();
        acknowledged.then_some(AcknowledgedPlayerSaveLikeCpp {
            groups,
            tutorials: receipt.tutorials,
        })
    }
}

/// Mutable save-operation capability for phases that may quarantine the session.
///
/// It retains only the selected save catalogs and a mutable borrow of SessionCore.
/// Capture reborrows the established read-only owner at the point where the save
/// request is produced; no Player or Core reference escapes this capability.
pub struct PlayerSaveOperationAccessLikeCpp<'a> {
    core: &'a mut SessionCore,
    talent_store: Option<&'a wow_data::TalentStore>,
    spell_store: Option<&'a wow_data::SpellStore>,
    chr_races_store: Option<&'a wow_data::character_progression::ChrRacesStore>,
    difficulty_store: Option<&'a wow_data::DifficultyStore>,
    item_effect_store: Option<&'a wow_data::ItemEffectStore>,
    enchantment_store: Option<&'a wow_data::SpellItemEnchantmentStore>,
    currency_types_store: Option<&'a wow_data::CurrencyTypesStore>,
    quest_store: Option<&'a wow_data::quest::QuestStore>,
    quest_status_keep_abandoned: Option<bool>,
}

impl SessionCore {
    /// Borrow the mutable owner needed by the complete save operation.
    pub fn player_save_operation_access_like_cpp<'a>(
        &'a mut self,
        talent_store: Option<&'a wow_data::TalentStore>,
        spell_store: Option<&'a wow_data::SpellStore>,
        chr_races_store: Option<&'a wow_data::character_progression::ChrRacesStore>,
        difficulty_store: Option<&'a wow_data::DifficultyStore>,
        item_effect_store: Option<&'a wow_data::ItemEffectStore>,
        enchantment_store: Option<&'a wow_data::SpellItemEnchantmentStore>,
        currency_types_store: Option<&'a wow_data::CurrencyTypesStore>,
        quest_store: Option<&'a wow_data::quest::QuestStore>,
        quest_status_keep_abandoned: Option<bool>,
    ) -> PlayerSaveOperationAccessLikeCpp<'a> {
        PlayerSaveOperationAccessLikeCpp {
            core: self,
            talent_store,
            spell_store,
            chr_races_store,
            difficulty_store,
            item_effect_store,
            enchantment_store,
            currency_types_store,
            quest_store,
            quest_status_keep_abandoned,
        }
    }
}

impl PlayerSaveOperationAccessLikeCpp<'_> {
    /// Capture through the existing read-only owner using this operation's stores.
    pub fn capture_like_cpp(
        &self,
        inputs: PlayerSaveSessionInputsLikeCpp<'_>,
    ) -> Option<CapturedPlayerSaveLikeCpp> {
        PlayerSaveOwnerAccessLikeCpp::new_like_cpp(
            &*self.core,
            self.talent_store,
            self.spell_store,
            self.chr_races_store,
            self.difficulty_store,
            self.item_effect_store,
            self.enchantment_store,
            self.currency_types_store,
            self.quest_store,
            self.quest_status_keep_abandoned,
        )
        .capture_like_cpp(inputs)
    }

    /// Apply a committed receipt through the existing incarnation-bound owner.
    pub fn acknowledge_like_cpp(
        &self,
        receipt: PlayerSaveReceiptLikeCpp,
        committed: &PlayerCharacterCommittedGroupsLikeCpp,
    ) -> Option<AcknowledgedPlayerSaveLikeCpp> {
        PlayerSaveOwnerAccessLikeCpp::acknowledge_like_cpp(&*self.core, receipt, committed)
    }

    /// Resolve the selected session Player GUID without exposing Core state.
    pub fn player_guid_like_cpp(&self) -> Option<wow_core::ObjectGuid> {
        self.core.player_guid()
    }

    /// Return the account identity used by save-operation diagnostics.
    pub fn account_id_like_cpp(&self) -> u32 {
        self.core.account_id
    }

    /// Borrow the established money owner for a save-operation phase.
    pub fn inventory_access_like_cpp(&self) -> crate::session::OwnedInventoryAccessLikeCpp<'_> {
        self.core.owned_inventory_access_like_cpp()
    }

    /// Borrow the existing session packet channel for ordered save-side effects.
    pub fn packet_publication_access_like_cpp(
        &self,
    ) -> crate::session::PacketPublicationAccessLikeCpp<'_> {
        self.core.packet_publication_access_like_cpp()
    }

    /// Snapshot the player's completed achievements and criteria progress alongside the
    /// configured durability port so `Player::SaveToDB` can persist them strictly outside
    /// any canonical map lock (`PlayerAchievementMgr::SaveToDB`, `AchievementMgr.cpp:307-356`).
    pub fn snapshot_achievements_and_criteria_for_save_like_cpp(
        &self,
    ) -> Option<(
        u64,
        std::sync::Arc<dyn wow_persistence::AchievementCriteriaPersistencePortLikeCpp>,
        Vec<wow_persistence::CharacterAchievementPersistRowLikeCpp>,
        Vec<wow_persistence::CharacterCriteriaProgressPersistRowLikeCpp>,
    )> {
        let port = std::sync::Arc::clone(
            self.core
                .directory
                .achievement_criteria_persistence
                .as_ref()?,
        );
        let guid_low = u64::try_from(self.core.player_guid()?.counter()).ok()?;
        let (earned, progress) = self.core.with_owned_player_like_cpp(|player| {
            let state = player.gameplay_state();
            let earned = state
                .achievements
                .iter()
                .map(
                    |rec| wow_persistence::CharacterAchievementPersistRowLikeCpp {
                        achievement_id: rec.achievement_id,
                        date: rec.completed_at.unwrap_or(0) as i64,
                    },
                )
                .collect();
            let progress = state
                .achievement_criteria
                .iter()
                .map(
                    |rec| wow_persistence::CharacterCriteriaProgressPersistRowLikeCpp {
                        criteria_id: rec.criteria_id,
                        counter: rec.counter,
                        date: rec.completed_at.unwrap_or(0) as i64,
                    },
                )
                .collect();
            (earned, progress)
        })?;
        Some((guid_low, port, earned, progress))
    }

    /// Whether this operation currently has no selected Player handle.
    #[cfg(any(test, feature = "test-fixtures"))]
    pub fn owner_handle_absent_like_cpp(&self) -> bool {
        self.core.player_handle_like_cpp.is_none()
    }

    /// Apply canonical full-save admission to the selected Player: transfer
    /// deferral and the resurrection phase gate share this owner operation.
    /// `None` means the session has no matching owner; the inner `None` means
    /// the Player's deferred-save revision could not be advanced.
    pub fn defer_player_save_for_transfer_like_cpp(&mut self) -> Option<Option<bool>> {
        let handle = self.core.player_handle_like_cpp?;
        if self.core.player_guid() != Some(handle.guid()) {
            return None;
        }
        self.core.with_owned_player_mut_like_cpp(|player| {
            player.defer_save_if_transfer_pending_like_cpp()
        })
    }

    /// Quarantine the session after an indeterminate save outcome.
    pub fn quarantine_like_cpp(&mut self, reason: &str) {
        self.core.kick(reason);
    }
}

#[cfg(test)]
#[path = "../../unit_tests/session/player_save_owner.rs"]
mod tests;
