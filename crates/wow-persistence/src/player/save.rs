//! Coherent full-save DTO groups and existing immediate talent-reset/XP persistence requests.
//! Mechanical relocation from lib.rs in #578; public crate-root paths are retained.

use crate::{LogicalDatabaseLikeCpp, PersistenceOutcomeLikeCpp};

/// One SQLx-free semantic Player snapshot.
///
/// This request deliberately describes Player state groups, not prepared
/// statements. The MariaDB adapter owns the current statement decomposition
/// and the exact order in which it appends those statements to the single
/// Characters-database transaction. C++ anchor: `Player.cpp:19312-19655`.
#[derive(Debug, Clone, PartialEq)]
pub struct PlayerCharacterSaveRequestLikeCpp {
    pub player_guid: u64,
    pub account_id: u32,
    pub wall_clock_unix_secs: i64,
    pub character: PlayerCharacterSnapshotSaveLikeCpp,
    /// Absolute durability values for Player-owned item objects that were
    /// already persisted by their creation/loot transaction.
    pub item_durability: Option<Vec<PlayerItemDurabilitySave>>,
    /// Complete dirty inventory-object snapshot and its position in the
    /// character inventory. `None` preserves item rows when inventory
    /// authority or required item metadata is incomplete.
    pub inventory_items: Option<Vec<PlayerItemSaveLikeCpp>>,
    /// Dirty currency rows selected from the canonical Player currency owner.
    /// `None` preserves rows when CurrencyTypes authority is unavailable.
    pub currencies: Option<crate::PlayerCurrencySaveRequestLikeCpp>,
    /// Selected race's complete sickness spell snapshot, including every
    /// persistable caster/item family for that spell. `None` preserves rows
    /// when canonical aura authority or catalogs are incomplete; an empty
    /// `families` list authorizes deleting the selected spell's rows.
    pub resurrection_sickness: Option<PlayerLifecycleAuraSpellSave>,
    /// Complete selected Ghost and Wisp spell-key snapshots.
    /// `None` preserves rows when canonical aura authority or catalogs are incomplete.
    pub ghost_wisp: Option<Vec<PlayerLifecycleAuraFamilySave>>,
    /// Complete C++ `Player::_SaveAuras` (`Player.cpp:19811-19866`) snapshot of
    /// persistable active player auras outside the dedicated
    /// `resurrection_sickness` and `ghost_wisp` fields. `Some(...)` authorizes
    /// full table replacement (`DEL_CHAR_AURA_EFFECT` + `DEL_CHAR_AURA`)
    /// followed by inserting `general_auras`, `resurrection_sickness`, and
    /// `ghost_wisp`. `None` preserves non-selected rows and falls back to
    /// per-spell reconciliation for `resurrection_sickness` / `ghost_wisp`.
    pub general_auras: Option<Vec<PlayerLifecycleAuraFamilySave>>,
    pub spells: Option<PlayerSpellSaveGroupLikeCpp>,
    pub skills: Option<Vec<PlayerSkillSaveLikeCpp>>,
    pub glyphs: Option<Vec<PlayerGlyphSaveLikeCpp>>,
    pub talents: Option<Vec<PlayerTalentSaveLikeCpp>>,
    pub spell_cooldowns: Option<Vec<PlayerSpellCooldownSaveLikeCpp>>,
    pub spell_charges: Option<Vec<PlayerSpellChargeSaveLikeCpp>>,
    pub action_buttons: Option<PlayerActionButtonsSaveLikeCpp>,
    pub equipment_sets: Option<Vec<PlayerEquipmentSetSaveLikeCpp>>,
    pub void_storage: Option<Vec<PlayerVoidStorageSlotSaveLikeCpp>>,
    /// Dirty native quest-status rows and per-quest deletes selected by the full-save owner.
    /// `Some(empty)` also acknowledges dirty source intents that require no SQL statement.
    pub quest_statuses: Option<Vec<crate::PlayerQuestStatusPersistenceRequestLikeCpp>>,
    pub tutorials: Option<PlayerTutorialsSaveLikeCpp>,
    pub instance_lock_times: Vec<PlayerInstanceLockTimeSaveLikeCpp>,
    pub played_time: PlayerPlayedTimeSaveLikeCpp,
    pub reputations: Vec<PlayerReputationSaveLikeCpp>,
    pub cuf_profiles: Option<Vec<PlayerCufProfileSlotSaveLikeCpp>>,
    /// Dirty trait configurations captured for C++ `Player::_SaveTraits` (`Player.cpp:26803-26892`).
    pub trait_configs: Vec<PlayerTraitConfigSaveMutationLikeCpp>,
    /// Derived combat stat snapshot for C++ `Player::_SaveStats` (`Player.cpp:20490-20531`).
    pub stats: Option<PlayerCharacterStatsSaveLikeCpp>,
}

/// C++ `Player::_SaveStats` (`character_stats`, 35 columns including `guid`).
#[derive(Debug, Clone, PartialEq)]
pub struct PlayerCharacterStatsSaveLikeCpp {
    pub max_health: u32,
    pub max_powers: [u32; 10],
    pub strength: u32,
    pub agility: u32,
    pub stamina: u32,
    pub intellect: u32,
    pub armor: u32,
    pub res_holy: u32,
    pub res_fire: u32,
    pub res_nature: u32,
    pub res_frost: u32,
    pub res_shadow: u32,
    pub res_arcane: u32,
    pub block_pct: f32,
    pub dodge_pct: f32,
    pub parry_pct: f32,
    pub crit_pct: f32,
    pub ranged_crit_pct: f32,
    pub spell_crit_pct: f32,
    pub attack_power: u32,
    pub ranged_attack_power: u32,
    pub spell_power: u32,
    pub resilience: u32,
    pub mastery: f32,
    pub versatility: i32,
}

impl PlayerCharacterSaveRequestLikeCpp {
    pub fn committed_groups_like_cpp(&self) -> PlayerCharacterCommittedGroupsLikeCpp {
        let (player_spells, fallback_player_spells) = match &self.spells {
            Some(PlayerSpellSaveGroupLikeCpp::Complete {
                fallback_rows_were_present,
                ..
            }) => (true, *fallback_rows_were_present),
            Some(PlayerSpellSaveGroupLikeCpp::Fallback { .. }) => (false, true),
            None => (false, false),
        };
        PlayerCharacterCommittedGroupsLikeCpp {
            player_spells,
            fallback_player_spells,
            player_skills: self.skills.is_some(),
            equipment_sets: self.equipment_sets.as_ref().is_some_and(|sets| {
                sets.iter()
                    .any(|set| set.state != PlayerEquipmentSetStateLikeCpp::Unchanged)
            }),
            tutorials_changed: self.tutorials.is_some(),
            tutorials_insert: self
                .tutorials
                .as_ref()
                .is_some_and(|tutorials| !tutorials.already_persisted),
            reputation: !self.reputations.is_empty(),
            inventory_items: self.inventory_items.is_some(),
            currencies: self.currencies.is_some(),
            quest_statuses: self.quest_statuses.is_some(),
            trait_configs: !self.trait_configs.is_empty(),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PlayerCharacterCommittedGroupsLikeCpp {
    pub player_spells: bool,
    pub fallback_player_spells: bool,
    pub player_skills: bool,
    pub equipment_sets: bool,
    pub tutorials_changed: bool,
    pub tutorials_insert: bool,
    pub reputation: bool,
    /// A coherent inventory-item group was included in this transaction.
    pub inventory_items: bool,
    /// A coherent currency group was included in this transaction.
    pub currencies: bool,
    /// A coherent dirty quest-status group was included in this transaction.
    pub quest_statuses: bool,
    /// One or more dirty trait configurations were included in this transaction.
    pub trait_configs: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerCharacterSaveResultLikeCpp {
    pub outcome: PersistenceOutcomeLikeCpp,
    pub committed: PlayerCharacterCommittedGroupsLikeCpp,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlayerCharacterSnapshotSaveLikeCpp {
    pub position: PlayerPositionSaveLikeCpp,
    pub level: u8,
    pub xp: u32,
    pub money: u64,
    pub rest_state: u8,
    pub player_flags: u32,
    pub rest_bonus: f32,
    pub logout_time: u64,
    pub is_logout_resting: bool,
    pub health: u32,
    pub powers: Option<[i32; 10]>,
    pub talent_reset_cost: u32,
    pub talent_reset_time: u64,
    /// C++ `Player::SaveToDB` persists `activeTalentGroup` & `bonusTalentGroups`
    /// (`Player.cpp:19539-19540`).
    pub active_talent_group: u8,
    pub bonus_talent_groups: u8,
    pub explored_zones: String,
    pub dungeon_difficulty: u32,
    pub raid_difficulty: u32,
    pub legacy_raid_difficulty: u32,
    /// C++ `Player::SaveToDB` persists `m_atLoginFlags`/`m_deathExpireTime`
    /// (`Player.cpp:19543,19545`).
    pub at_login_flags: u16,
    pub death_expire_time: i64,
}

/// One dirty, already-persisted item whose current durability belongs to this
/// character's full-save transaction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerItemDurabilitySave {
    pub item_guid: u64,
    pub durability: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerItemSaveStateLikeCpp {
    New,
    Changed,
    Removed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerItemGemSaveLikeCpp {
    pub item_id: u32,
    pub bonus_list_ids: String,
    pub context: u8,
}

/// One complete `Item::SaveToDB` projection plus the `Player::_SaveInventory`
/// link operation for the same object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerItemSaveLikeCpp {
    pub state: PlayerItemSaveStateLikeCpp,
    pub item_guid: u64,
    pub item_entry: u32,
    pub owner_guid: u64,
    pub creator_guid: u64,
    pub gift_creator_guid: u64,
    pub count: u32,
    pub expiration: u32,
    pub charges: String,
    pub dynamic_flags: u32,
    pub enchantments: String,
    pub durability: u32,
    pub played_time: u32,
    pub text: String,
    pub battle_pet_species_id: u32,
    pub battle_pet_breed_data: u32,
    pub battle_pet_level: u32,
    pub battle_pet_display_id: u32,
    pub random_properties_id: i32,
    pub property_seed: i32,
    pub context: u8,
    pub bag_guid: u64,
    pub slot: u8,
    pub gems: Option<[PlayerItemGemSaveLikeCpp; 3]>,
    pub transmog: Option<[u32; 18]>,
    pub wrapped: bool,
}

/// One selected lifecycle spell and the complete persistable database-key set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerLifecycleAuraSpellSave {
    pub spell_id: u32,
    pub families: Vec<PlayerLifecycleAuraFamilySave>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerLifecycleAuraFamilySave {
    pub spell_id: u32,
    pub caster_guid_binary: [u8; 16],
    pub item_guid_binary: [u8; 16],
    pub auras: Vec<PlayerLifecycleAuraSave>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerLifecycleAuraSave {
    pub difficulty: u8,
    pub stack_count: u8,
    pub max_duration: i32,
    pub remaining_duration: i32,
    pub charges: u8,
    pub recalculate_mask: u32,
    pub cast_item_id: u32,
    pub cast_item_level: i32,
    pub effects: Vec<PlayerLifecycleAuraEffectSave>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerLifecycleAuraEffectSave {
    pub index: u8,
    pub amount: i32,
    pub base_amount: i32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerPositionSaveLikeCpp {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub orientation: f32,
    pub map_id: u16,
    pub instance_id: u32,
    pub zone_id: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlayerSpellSaveGroupLikeCpp {
    Complete {
        rows: Vec<PlayerSpellSaveLikeCpp>,
        fallback_rows_were_present: bool,
    },
    Fallback {
        rows: Vec<PlayerFallbackSpellSaveLikeCpp>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerSpellStateLikeCpp {
    Unchanged,
    Changed,
    New,
    Removed,
    Temporary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerSpellSaveLikeCpp {
    pub spell_id: i32,
    pub active: bool,
    pub disabled: bool,
    pub dependent: bool,
    pub favorite: bool,
    pub state: PlayerSpellStateLikeCpp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerFallbackSpellSaveLikeCpp {
    pub spell_id: i32,
    pub active: bool,
    pub dependent: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerSkillSaveLikeCpp {
    pub skill_id: u16,
    pub value: u16,
    pub max: u16,
    pub profession_slot: i8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerGlyphSaveLikeCpp {
    pub talent_group: u8,
    pub glyph_slot: u8,
    pub glyph_id: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerTalentSaveLikeCpp {
    pub talent_id: u32,
    pub rank: u8,
    pub talent_group: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerSpellCooldownSaveLikeCpp {
    pub spell_id: u32,
    pub item_id: u32,
    pub cooldown_end_unix_secs: i64,
    pub category_id: u32,
    pub category_end_unix_secs: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerSpellChargeSaveLikeCpp {
    pub category_id: u32,
    pub recharge_start_unix_secs: i64,
    pub recharge_end_unix_secs: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerActionButtonsSaveLikeCpp {
    pub spec: u8,
    pub trait_config_id: i32,
    pub rows: Vec<PlayerActionButtonSaveLikeCpp>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerActionButtonSaveLikeCpp {
    pub button: u8,
    pub packed_action: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerEquipmentSetTypeLikeCpp {
    Equipment,
    Transmog,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerEquipmentSetStateLikeCpp {
    Unchanged,
    Changed,
    New,
    Deleted,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerEquipmentSetSaveLikeCpp {
    pub set_guid: u64,
    pub set_id: u32,
    pub set_type: PlayerEquipmentSetTypeLikeCpp,
    pub state: PlayerEquipmentSetStateLikeCpp,
    pub name: String,
    pub icon: String,
    pub ignore_mask: u32,
    pub assigned_spec_index: i32,
    pub pieces: Vec<u64>,
    pub appearances: Vec<i32>,
    pub enchants: [i32; 2],
}

/// One trait entry row for `CHAR_INS_CHAR_TRAIT_ENTRIES` (`Player.cpp:26857-26867`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerTraitEntrySaveLikeCpp {
    pub trait_node_id: i32,
    pub trait_node_entry_id: i32,
    pub rank: i32,
    pub granted_ranks: i32,
}

/// Dirty trait configuration mutation for C++ `Player::_SaveTraits` (`Player.cpp:26803-26892`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlayerTraitConfigSaveMutationLikeCpp {
    Changed {
        trait_config_id: i32,
        config_type: i32,
        chr_specialization_id: i32,
        combat_config_flags: i32,
        local_identifier: i32,
        skill_line_id: i32,
        trait_system_id: i32,
        name: String,
        entries: Vec<PlayerTraitEntrySaveLikeCpp>,
    },
    Removed {
        trait_config_id: i32,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerVoidStorageSaveLikeCpp {
    pub item_id: u64,
    pub item_entry: u32,
    pub creator_guid: u64,
    pub fixed_scaling_level: u32,
    pub random_properties_id: i32,
    pub random_properties_seed: i32,
    pub context: u8,
}

/// One retained talent row written by C++ `Player::_SaveTalents` after the
/// active talent group has been reset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerTalentResetSaveRowLikeCpp {
    pub talent_id: u32,
    pub rank: u8,
    pub talent_group: u8,
}

/// The complete represented talent-reset transaction.
///
/// `money_before`/`money_after` are part of the durability contract rather
/// than gameplay state here: the MariaDB adapter uses the absolute money row
/// to reconcile a lost COMMIT reply. Equal values deliberately prove nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerTalentResetPersistenceRequestLikeCpp {
    pub player_guid: u64,
    pub money_before: u64,
    pub money_after: u64,
    pub reset_cost: u32,
    pub reset_time_secs: u64,
    pub retained_talents: Vec<PlayerTalentResetSaveRowLikeCpp>,
}

impl PlayerTalentResetPersistenceRequestLikeCpp {
    pub fn logical_database(&self) -> LogicalDatabaseLikeCpp {
        LogicalDatabaseLikeCpp::Characters
    }
}

/// The optional online rest-state row that accompanies one represented XP
/// durability write. Gameplay owns the values; the adapter owns their SQL
/// representation and transaction order.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerXpRestStateSaveLikeCpp {
    pub rest_state: u8,
    pub player_flags: u32,
    pub rest_bonus: f32,
}

/// One SQLx-free request for Rusty's represented immediate XP durability
/// boundary. Legacy C++ mutates XP in `Player::GiveXP` and persists it through
/// the ordinary Player save; this contract deliberately preserves Rust's
/// current immediate transaction without claiming parity for its timing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerXpPersistenceRequestLikeCpp {
    pub player_guid: u64,
    pub level_changed: bool,
    pub level: u8,
    pub xp: u32,
    pub rest: Option<PlayerXpRestStateSaveLikeCpp>,
}

impl PlayerXpPersistenceRequestLikeCpp {
    pub fn logical_database(&self) -> LogicalDatabaseLikeCpp {
        LogicalDatabaseLikeCpp::Characters
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerVoidStorageSlotSaveLikeCpp {
    pub slot: u8,
    pub item: Option<PlayerVoidStorageSaveLikeCpp>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerTutorialsSaveLikeCpp {
    pub tutorials: [u32; 8],
    pub already_persisted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerInstanceLockTimeSaveLikeCpp {
    pub instance_id: u32,
    pub release_time: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerPlayedTimeSaveLikeCpp {
    pub total_time: u32,
    pub level_time: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerReputationSaveLikeCpp {
    pub faction_id: u16,
    pub standing: i32,
    pub flags: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerCufProfileSaveLikeCpp {
    pub profile_name: String,
    pub frame_height: u16,
    pub frame_width: u16,
    pub sort_by: u8,
    pub health_text: u8,
    pub bool_options: u32,
    pub top_point: u8,
    pub bottom_point: u8,
    pub left_point: u8,
    pub top_offset: u16,
    pub bottom_offset: u16,
    pub left_offset: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerCufProfileSlotSaveLikeCpp {
    pub profile_id: u8,
    pub profile: Option<PlayerCufProfileSaveLikeCpp>,
}
