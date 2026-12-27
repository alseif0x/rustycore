// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.152 end-to-end integration tests (`L18` / `L19` / `L24` / `#48`):
//! 1. Full `character_achievement_progress` login hydration via
//!    `AchievementCriteriaPersistencePortLikeCpp` (merging with legacy `4093` by max
//!    counter, plus fallback achievement loading and negative error handling).
//! 2. Live `Player::SaveToDB` (`save_current_player_to_db_with_generator_like_cpp`)
//!    flushing earned achievements and criteria progress outside locks only on `Applied`
//!    (and NOT when the primary save rolls back).
//! 3. Live `SPELL_EFFECT_APPLY_GLYPH` (`74`) and `CMSG_REMOVE_GLYPH` (`0x3300`)
//!    write-through via `GlyphAndPetTalentPersistencePortLikeCpp`, plus level-cap and
//!    empty/invalid-slot negative guards.
//! 4. `reset_pet_talents_and_persist_like_cpp` COMMIT fence: commits clear pet talents
//!    and persist retained spells; `DefinitelyRolledBack` leaves in-memory state intact.

use std::sync::{Arc, Mutex};

use wow_constants::{ClientOpcodes, DeathState};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::map::{MAP_COMMON, MapEntry, MapStore};
use wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_GLYPH;
use wow_data::spell_db2::{
    SpellCastTimesStore, SpellCastingRequirementsStore, SpellCategoriesEntry, SpellCategoriesStore,
    SpellCooldownsStore, SpellEffectDb2Entry, SpellEffectDb2Store, SpellInterruptsStore,
    SpellMiscEntry, SpellMiscStore, SpellPowerDifficultyStore, SpellPowerStore,
    SpellShapeshiftStore,
};
use wow_data::{
    DifficultyStore, EffectiveCoreSpellDb2StoresLikeCpp, SpellCategoryStore,
    SpellClassOptionsStore, SpellEffectInfo, SpellInfo, SpellXSpellVisualStore,
};
use wow_entities::{
    Player, PlayerAchievementCriteriaRecord, PlayerAchievementRecord, SpellCastMetadata,
};
use wow_map::{MapKey, MapManager};
use wow_packet::WorldPacket;
use wow_packet::packets::spell::{SpellCastVisual, SpellTargetData};
use wow_persistence::{
    AccountCollectionLoadOutcomeLikeCpp, AccountCollectionLoadRequestLikeCpp,
    AccountCollectionSaveLikeCpp, AchievementCriteriaPersistenceOutcomeLikeCpp,
    AchievementCriteriaPersistencePortLikeCpp, ArenaPetPersistenceOutcomeLikeCpp,
    CharacterAchievementPersistRowLikeCpp, CharacterCriteriaProgressPersistRowLikeCpp,
    CharacterGlyphPersistRowLikeCpp, GlyphAndPetTalentPersistencePortLikeCpp,
    PersistenceFutureLikeCpp, PersistenceOutcomeLikeCpp, PetSpellPersistRowLikeCpp,
    PlayerAchievementCompletionLoadRowLikeCpp, PlayerAchievementDataLoadLikeCpp,
    PlayerBankSlotPurchaseRequestLikeCpp, PlayerBuybackClearRequestLikeCpp,
    PlayerCharacterBaseLoadOutcomeLikeCpp, PlayerCharacterBaseLoadRequestLikeCpp,
    PlayerCharacterSaveRequestLikeCpp, PlayerCharacterSaveResultLikeCpp,
    PlayerCriteriaProgressLoadRowLikeCpp, PlayerCurrencySaveRequestLikeCpp,
    PlayerDurabilityRepairSaveLikeCpp, PlayerHomebindPersistenceRequestLikeCpp,
    PlayerInitialWorldStatesLoadOutcomeLikeCpp, PlayerLifecyclePortLikeCpp,
    PlayerLoginAdmissionLoadOutcomeLikeCpp, PlayerLoginAdmissionLoadRequestLikeCpp,
    PlayerLoginAuxiliaryLoadOutcomeLikeCpp, PlayerLoginAuxiliaryLoadRequestLikeCpp,
    PlayerLoginAuxiliaryLoadedLikeCpp, PlayerLoginItemRepairRequestLikeCpp,
    PlayerLoginPetTalentResetOutcomeLikeCpp, PlayerLoginTransportLoadOutcomeLikeCpp,
    PlayerLoginTransportLoadRequestLikeCpp, PlayerMoneyTransactionOutcomeLikeCpp,
    PlayerMoneyTransactionRequestLikeCpp, PlayerMoneyWriteRequestLikeCpp, PlayerOfflineMarkLikeCpp,
    PlayerOnlineMarkRequestLikeCpp, PlayerRealmCharacterCountRefreshRequestLikeCpp,
    PlayerTalentResetPersistenceRequestLikeCpp, PlayerUncageItemStateLoadOutcomeLikeCpp,
    PlayerUncageItemStateRequestLikeCpp, PlayerXpPersistenceRequestLikeCpp,
};
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{
    CreatureAggroConfigLikeCpp, PlayerSaveOutcomeLikeCpp, SessionHandlerCatalogsLikeCpp,
    WorldSession,
};
use wow_world_core::session::{SessionHubHostLikeCpp, SessionState};
use wow_world_entities::{
    CreatureSpawnCatalogsLikeCpp, PetTalentStateLikeCpp, reset_pet_talents_and_persist_like_cpp,
};
use wow_world_lifecycle::{
    PetSessionHostLikeCpp, save_current_player_to_db_with_generator_like_cpp,
};
use wow_world_spell::execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp;

type AchSaveCall = (
    u64,
    Vec<CharacterAchievementPersistRowLikeCpp>,
    Vec<CharacterCriteriaProgressPersistRowLikeCpp>,
);

struct InMemoryAchievementPort {
    load_achievements: Mutex<Result<Vec<CharacterAchievementPersistRowLikeCpp>, String>>,
    load_progress: Mutex<Result<Vec<CharacterCriteriaProgressPersistRowLikeCpp>, String>>,
    saves: Mutex<Vec<AchSaveCall>>,
}

impl AchievementCriteriaPersistencePortLikeCpp for InMemoryAchievementPort {
    fn load_character_achievements_like_cpp(
        &self,
        _character_guid_low: u64,
    ) -> PersistenceFutureLikeCpp<'_, Result<Vec<CharacterAchievementPersistRowLikeCpp>, String>>
    {
        let res = self.load_achievements.lock().unwrap().clone();
        Box::pin(async move { res })
    }

    fn load_character_criteria_progress_like_cpp(
        &self,
        _character_guid_low: u64,
    ) -> PersistenceFutureLikeCpp<'_, Result<Vec<CharacterCriteriaProgressPersistRowLikeCpp>, String>>
    {
        let res = self.load_progress.lock().unwrap().clone();
        Box::pin(async move { res })
    }

    fn save_character_achievements_and_criteria_like_cpp<'a>(
        &'a self,
        character_guid_low: u64,
        earned: &'a [CharacterAchievementPersistRowLikeCpp],
        progress: &'a [CharacterCriteriaProgressPersistRowLikeCpp],
    ) -> PersistenceFutureLikeCpp<'a, AchievementCriteriaPersistenceOutcomeLikeCpp> {
        self.saves
            .lock()
            .unwrap()
            .push((character_guid_low, earned.to_vec(), progress.to_vec()));
        Box::pin(async move { AchievementCriteriaPersistenceOutcomeLikeCpp::Committed })
    }

    fn delete_character_achievements_and_criteria_like_cpp(
        &self,
        _character_guid_low: u64,
    ) -> PersistenceFutureLikeCpp<'_, AchievementCriteriaPersistenceOutcomeLikeCpp> {
        Box::pin(async move { AchievementCriteriaPersistenceOutcomeLikeCpp::Committed })
    }
}

#[derive(Default)]
struct InMemoryGlyphPetPort {
    glyph_saves: Mutex<Vec<(u64, Vec<CharacterGlyphPersistRowLikeCpp>)>>,
    pet_resets: Mutex<Vec<(u32, Vec<PetSpellPersistRowLikeCpp>)>>,
    fail_pet_reset: Mutex<bool>,
}

impl GlyphAndPetTalentPersistencePortLikeCpp for InMemoryGlyphPetPort {
    fn load_character_glyphs_like_cpp(
        &self,
        _player_guid_low: u64,
    ) -> PersistenceFutureLikeCpp<'_, Result<Vec<CharacterGlyphPersistRowLikeCpp>, String>> {
        Box::pin(async move { Ok(Vec::new()) })
    }

    fn save_character_glyphs_like_cpp(
        &self,
        player_guid_low: u64,
        glyphs: Vec<CharacterGlyphPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
        self.glyph_saves
            .lock()
            .unwrap()
            .push((player_guid_low, glyphs));
        Box::pin(async move { ArenaPetPersistenceOutcomeLikeCpp::Committed })
    }

    fn reset_pet_talents_db_like_cpp(
        &self,
        pet_number: u32,
        retained_spells: Vec<PetSpellPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
        self.pet_resets
            .lock()
            .unwrap()
            .push((pet_number, retained_spells));
        let fail = *self.fail_pet_reset.lock().unwrap();
        Box::pin(async move {
            if fail {
                ArenaPetPersistenceOutcomeLikeCpp::DefinitelyRolledBack {
                    reason: "simulated rollback".into(),
                }
            } else {
                ArenaPetPersistenceOutcomeLikeCpp::Committed
            }
        })
    }
}

struct StubLifecyclePort {
    aux_achievements: Mutex<PlayerAchievementDataLoadLikeCpp>,
    save_outcome: Mutex<PersistenceOutcomeLikeCpp>,
}

impl StubLifecyclePort {
    fn new(aux: PlayerAchievementDataLoadLikeCpp, outcome: PersistenceOutcomeLikeCpp) -> Self {
        Self {
            aux_achievements: Mutex::new(aux),
            save_outcome: Mutex::new(outcome),
        }
    }
}

impl PlayerLifecyclePortLikeCpp for StubLifecyclePort {
    fn mark_offline_like_cpp<'a>(
        &'a self,
        _: PlayerOfflineMarkLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 0 } })
    }
    fn persist_homebind_like_cpp<'a>(
        &'a self,
        _: PlayerHomebindPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 0 } })
    }
    fn clear_buyback_like_cpp<'a>(
        &'a self,
        _: PlayerBuybackClearRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 0 } })
    }
    fn persist_money_transaction_like_cpp<'a>(
        &'a self,
        _: PlayerMoneyTransactionRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PlayerMoneyTransactionOutcomeLikeCpp> {
        unreachable!("unexpected persist_money_transaction_like_cpp")
    }
    fn persist_bank_slot_purchase_like_cpp<'a>(
        &'a self,
        _: PlayerBankSlotPurchaseRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PlayerMoneyTransactionOutcomeLikeCpp> {
        unreachable!("unexpected persist_bank_slot_purchase_like_cpp")
    }
    fn load_uncage_item_state_like_cpp<'a>(
        &'a self,
        _: PlayerUncageItemStateRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PlayerUncageItemStateLoadOutcomeLikeCpp> {
        unreachable!("unexpected load_uncage_item_state_like_cpp")
    }
    fn persist_durability_repair_like_cpp<'a>(
        &'a self,
        _: PlayerDurabilityRepairSaveLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 0 } })
    }
    fn persist_money_write_like_cpp<'a>(
        &'a self,
        _: PlayerMoneyWriteRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 0 } })
    }
    fn persist_currency_save_like_cpp<'a>(
        &'a self,
        _: PlayerCurrencySaveRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 0 } })
    }
    fn persist_talent_reset_like_cpp<'a>(
        &'a self,
        _: PlayerTalentResetPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 0 } })
    }
    fn persist_xp_like_cpp<'a>(
        &'a self,
        _: PlayerXpPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 0 } })
    }
    fn refresh_realm_character_count_like_cpp<'a>(
        &'a self,
        _: PlayerRealmCharacterCountRefreshRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 0 } })
    }
    fn load_initial_world_states_like_cpp<'a>(
        &'a self,
    ) -> PersistenceFutureLikeCpp<'a, PlayerInitialWorldStatesLoadOutcomeLikeCpp> {
        unreachable!("unexpected load_initial_world_states_like_cpp")
    }
    fn load_login_transports_like_cpp<'a>(
        &'a self,
        _: PlayerLoginTransportLoadRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PlayerLoginTransportLoadOutcomeLikeCpp> {
        unreachable!("unexpected load_login_transports_like_cpp")
    }
    fn load_character_base_like_cpp<'a>(
        &'a self,
        _: PlayerCharacterBaseLoadRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PlayerCharacterBaseLoadOutcomeLikeCpp> {
        unreachable!("unexpected load_character_base_like_cpp")
    }
    fn load_account_collection_like_cpp<'a>(
        &'a self,
        _: AccountCollectionLoadRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, AccountCollectionLoadOutcomeLikeCpp> {
        unreachable!("unexpected load_account_collection_like_cpp")
    }
    fn load_login_admission_like_cpp<'a>(
        &'a self,
        _: PlayerLoginAdmissionLoadRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PlayerLoginAdmissionLoadOutcomeLikeCpp> {
        unreachable!("unexpected load_login_admission_like_cpp")
    }
    fn load_login_auxiliary_like_cpp<'a>(
        &'a self,
        request: PlayerLoginAuxiliaryLoadRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PlayerLoginAuxiliaryLoadOutcomeLikeCpp> {
        match request {
            PlayerLoginAuxiliaryLoadRequestLikeCpp::AchievementData { .. } => {
                let data = self.aux_achievements.lock().unwrap().clone();
                Box::pin(async move {
                    PlayerLoginAuxiliaryLoadOutcomeLikeCpp::Loaded(
                        PlayerLoginAuxiliaryLoadedLikeCpp::AchievementData(data),
                    )
                })
            }
            other => unreachable!("unexpected auxiliary load: {other:?}"),
        }
    }
    fn persist_login_item_repairs_like_cpp<'a>(
        &'a self,
        _: PlayerLoginItemRepairRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 0 } })
    }
    fn reset_login_pet_talents_like_cpp<'a>(
        &'a self,
        _: u64,
    ) -> PersistenceFutureLikeCpp<'a, PlayerLoginPetTalentResetOutcomeLikeCpp> {
        unreachable!("unexpected reset_login_pet_talents_like_cpp")
    }
    fn mark_player_online_like_cpp<'a>(
        &'a self,
        _: PlayerOnlineMarkRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 0 } })
    }
    fn save_account_collection_like_cpp<'a>(
        &'a self,
        _: AccountCollectionSaveLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 0 } })
    }
    fn save_character_like_cpp<'a>(
        &'a self,
        request: PlayerCharacterSaveRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PlayerCharacterSaveResultLikeCpp> {
        let committed = request.committed_groups_like_cpp();
        let outcome = self.save_outcome.lock().unwrap().clone();
        Box::pin(async move { PlayerCharacterSaveResultLikeCpp { outcome, committed } })
    }
}

fn build_glyph_spell_store(
    spell_id: i32,
    slot: i32,
    glyph_id: i32,
) -> (Arc<wow_data::SpellStore>, Arc<SpellMiscStore>) {
    let mut store =
        wow_world_test_support::spell_catalog::canonical_spell_store([(spell_id as u32, 0u8)]);
    let eff = SpellEffectDb2Entry {
        id: 1,
        spell_id: spell_id as u32,
        difficulty_id: 0,
        effect_index: 0,
        effect: SPELL_EFFECT_APPLY_GLYPH,
        effect_aura: 0,
        effect_aura_period: 0,
        effect_attributes: 0,
        effect_amplitude: 0.0,
        effect_bonus_coefficient: 0.0,
        effect_chain_amplitude: 1.0,
        effect_chain_targets: 0,
        effect_item_type: 0,
        effect_mechanic: 0,
        effect_points_per_resource: 0.0,
        effect_pos_facing: 0.0,
        effect_real_points_per_level: 0.0,
        effect_trigger_spell: 0,
        bonus_coefficient_from_ap: 0.0,
        pvp_multiplier: 1.0,
        coefficient: 0.0,
        variance: 0.0,
        resource_coefficient: 0.0,
        group_size_base_points_coefficient: 0.0,
        effect_base_points: slot,
        effect_die_sides: 0,
        effect_misc_value: [glyph_id, 0],
        effect_radius_index: [0; 2],
        effect_spell_class_mask: [0; 4],
        implicit_target: [1, 0],
    };
    let info_effects = vec![SpellEffectInfo {
        effect_index: 0,
        effect: SPELL_EFFECT_APPLY_GLYPH,
        effect_aura: 0,
        effect_base_points: slot,
        effect_misc_value_1: glyph_id,
        effect_misc_value_2: 0,
        ..Default::default()
    }];
    store.insert(
        spell_id,
        SpellInfo {
            spell_id,
            cast_time_ms: 0,
            cooldown_ms: 0,
            recovery_time_ms: 0,
            effect_type: SPELL_EFFECT_APPLY_GLYPH,
            effect_base_points: slot,
            effect_bonus_coefficient: 0.0,
            aura_type: None,
            display_flags: 0,
            requires_spell_focus: 0,
            power_costs: Vec::new(),
            effects: info_effects,
        },
    );
    let cat = SpellCategoriesEntry {
        id: 1,
        spell_id: spell_id as u32,
        difficulty_id: 0,
        category: 0,
        defense_type: 1,
        dispel_type: 0,
        mechanic: 0,
        prevention_type: 0,
        start_recovery_category: 0,
        charge_category: 0,
    };
    let misc = SpellMiscEntry {
        id: 1,
        attributes: [0; 15],
        difficulty_id: 0,
        casting_time_index: 0,
        duration_index: 0,
        range_index: 0,
        school_mask: 1,
        speed: 0.0,
        launch_delay: 0.0,
        min_duration: 0.0,
        spell_icon_file_data_id: 0,
        active_icon_file_data_id: 0,
        content_tuning_id: 0,
        show_future_spell_player_condition_id: 0,
        spell_id: spell_id as u32,
    };
    let misc_store = Arc::new(SpellMiscStore::from_entries([misc.clone()]));
    let hydrated = Arc::new(store.hydrate_effective_core_db2_like_cpp(
        EffectiveCoreSpellDb2StoresLikeCpp::new(
            SpellCategoriesStore::from_entries([cat]),
            SpellMiscStore::from_entries([misc]),
            SpellEffectDb2Store::from_entries([eff]),
            SpellShapeshiftStore::from_entries([]),
            SpellInterruptsStore::from_entries([]),
            SpellCastTimesStore::from_entries([]),
            SpellCooldownsStore::from_entries([]),
            SpellCastingRequirementsStore::from_entries([]),
            SpellPowerStore::from_entries([]),
            SpellPowerDifficultyStore::from_entries([]),
        ),
    ));
    (hydrated, misc_store)
}

fn build_session_with_player(
    guid_low: u64,
    level: u8,
    spell_stores: Option<(Arc<wow_data::SpellStore>, Arc<SpellMiscStore>)>,
) -> (WorldSession, Arc<Mutex<MapManager>>, ObjectGuid) {
    let mut mgr = MapManager::new(300_000, 100);
    mgr.create_world_map(0, 0);
    let guid = ObjectGuid::create_player(1, guid_low as i64);
    let mut player = Box::new(Player::new(Some(guid_low), false));
    player.unit_mut().world_mut().object_mut().create(guid);
    player.unit_mut().set_level(level);
    player.unit_mut().set_death_state(DeathState::Alive);
    player.unit_mut().set_max_health(500);
    player.unit_mut().set_health(500);
    let handle = mgr.install_detached_player_like_cpp(player).unwrap();
    mgr.attach_player_like_cpp(
        handle,
        MapKey::new(0, 0),
        Position::new(10.0, 20.0, 0.0, 0.0),
    )
    .unwrap();
    let mgr = Arc::new(Mutex::new(mgr));

    let (_ptx, prx) = flume::bounded(8);
    let (stx, _srx) = flume::unbounded();
    let (rtx, _rrx) = flume::unbounded();
    let mut session = WorldSession::new(
        guid_low as u32,
        format!("P2152_{guid_low}"),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
        prx,
        stx,
        build_dispatch_table(),
    );
    session.set_canonical_map_manager(Arc::clone(&mgr));
    session.set_map_store(Arc::new(MapStore::from_entries([MapEntry {
        id: 0,
        instance_type: MAP_COMMON,
        expansion_id: 2,
        parent_map_id: -1,
        cosmetic_parent_map_id: -1,
        flags1: 0,
        flags2: 0,
    }])));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = 0;
        core.install_realm_send_channel_for_test(rtx);
    }
    let _ = SessionHubHostLikeCpp::core(&session).mutate_canonical_player_like_cpp(|p| {
        p.unit_mut().world_mut().object_mut().add_to_world();
    });
    if let Some((spell_store, spell_misc_store)) = spell_stores {
        let cat = wow_world_quest::QuestItemStorageHostLikeCpp::catalogs_mut(&mut session);
        cat.spell_catalogs.spell_store = Some(spell_store);
        cat.spell_catalogs.spell_misc_store = Some(spell_misc_store);
        cat.difficulty_store = Some(Arc::new(DifficultyStore::from_entries([])));
        session.set_spell_category_store(Arc::new(SpellCategoryStore::from_entries([])));
        session.set_spell_class_options_store(Arc::new(SpellClassOptionsStore::from_entries([])));
        wow_world::session::install_serverside_spell_catalog(
            &mut session,
            Arc::new(wow_data::ServersideSpellStoreLikeCpp::default()),
        );
        session.set_creature_aggro_config_like_cpp(CreatureAggroConfigLikeCpp {
            spell_x_spell_visual_store: Some(Arc::new(SpellXSpellVisualStore::from_entries([]))),
            ..Default::default()
        });
        wow_world_spell::set_player_aura_authority_complete_like_cpp(&mut session, true);
    }
    session.set_state(SessionState::LoggedIn);
    (session, mgr, guid)
}

#[tokio::test]
async fn achievement_criteria_login_hydration_and_player_save_commit_fence() {
    let (mut session, _mgr, guid) = build_session_with_player(15201, 80, None);

    // 1. Login hydration merges legacy 4093 with full character_achievement_progress via max counter.
    let lifecycle_port = Arc::new(StubLifecyclePort::new(
        PlayerAchievementDataLoadLikeCpp {
            completed_achievements: vec![PlayerAchievementCompletionLoadRowLikeCpp {
                achievement_id: 100,
                date: 1_700_000_000,
            }],
            loot_money_criteria_progress: Some(PlayerCriteriaProgressLoadRowLikeCpp {
                criteria_id: 4093,
                counter: 250,
                date: 1_700_000_010,
            }),
        },
        PersistenceOutcomeLikeCpp::Applied { rows: 1 },
    ));
    let ach_port = Arc::new(InMemoryAchievementPort {
        load_achievements: Mutex::new(Ok(vec![CharacterAchievementPersistRowLikeCpp {
            achievement_id: 200,
            date: 1_700_000_050,
        }])),
        load_progress: Mutex::new(Ok(vec![
            CharacterCriteriaProgressPersistRowLikeCpp {
                criteria_id: 4093,
                counter: 900,
                date: 1_700_000_090,
            },
            CharacterCriteriaProgressPersistRowLikeCpp {
                criteria_id: 7001,
                counter: 12,
                date: 1_700_000_091,
            },
            CharacterCriteriaProgressPersistRowLikeCpp {
                criteria_id: 7002,
                counter: 5,
                date: 1_700_000_092,
            },
        ])),
        saves: Mutex::new(Vec::new()),
    });
    session.set_player_lifecycle_port_like_cpp(
        Arc::clone(&lifecycle_port) as Arc<dyn PlayerLifecyclePortLikeCpp>
    );
    session
        .core_mut()
        .directory
        .achievement_criteria_persistence =
        Some(Arc::clone(&ach_port) as Arc<dyn AchievementCriteriaPersistencePortLikeCpp>);

    let loaded = {
        let (state, mut hub) = session.split_pets_mut();
        state.load_completed_achievements_like_cpp(&mut hub).await
    };
    assert!(loaded, "combined login hydration must succeed");

    let (achs, crits) = session
        .core()
        .with_owned_player_like_cpp(|p| {
            (
                p.gameplay_state().achievements.clone(),
                p.gameplay_state().achievement_criteria.clone(),
            )
        })
        .unwrap();
    assert_eq!(achs.len(), 1);
    assert_eq!(achs[0].achievement_id, 100);
    assert_eq!(
        crits.len(),
        3,
        "must hydrate all 3 distinct criteria without duplicating 4093"
    );
    assert_eq!(
        crits
            .iter()
            .find(|c| c.criteria_id == 4093)
            .unwrap()
            .counter,
        900
    );
    assert_eq!(
        crits
            .iter()
            .find(|c| c.criteria_id == 7001)
            .unwrap()
            .counter,
        12
    );
    assert_eq!(
        crits
            .iter()
            .find(|c| c.criteria_id == 7002)
            .unwrap()
            .counter,
        5
    );

    // 2. Player::SaveToDB flushes achievements & criteria strictly when primary save returns Applied.
    let _ = session.core().mutate_canonical_player_like_cpp(|p| {
        p.gameplay_state_mut()
            .achievements
            .push(PlayerAchievementRecord {
                achievement_id: 300,
                completed_at: Some(1_700_000_200),
            });
        p.gameplay_state_mut()
            .achievement_criteria
            .push(PlayerAchievementCriteriaRecord {
                criteria_id: 7003,
                counter: 42,
                completed_at: Some(1_700_000_201),
            });
    });
    let guid_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let outcome = save_current_player_to_db_with_generator_like_cpp(&mut session, &guid_gen).await;
    assert_eq!(outcome, PlayerSaveOutcomeLikeCpp::Applied);
    {
        let saves = ach_port.saves.lock().unwrap();
        assert_eq!(
            saves.len(),
            1,
            "Applied save must flush achievement/criteria port once"
        );
        assert_eq!(saves[0].0, guid.counter() as u64);
        assert_eq!(saves[0].1.len(), 2);
        assert!(
            saves[0]
                .1
                .iter()
                .any(|r| r.achievement_id == 300 && r.date == 1_700_000_200)
        );
        assert_eq!(saves[0].2.len(), 4);
        assert!(
            saves[0]
                .2
                .iter()
                .any(|r| r.criteria_id == 7003 && r.counter == 42)
        );
    }

    // 3. Negative COMMIT fence: when primary save rolls back, achievement port is NOT written.
    *lifecycle_port.save_outcome.lock().unwrap() = PersistenceOutcomeLikeCpp::Failed {
        reason: "primary rollback".into(),
    };
    let failed_outcome =
        save_current_player_to_db_with_generator_like_cpp(&mut session, &guid_gen).await;
    assert_eq!(failed_outcome, PlayerSaveOutcomeLikeCpp::Failed);
    assert_eq!(
        ach_port.saves.lock().unwrap().len(),
        1,
        "rolled-back primary save must NOT write character_achievement/progress"
    );

    // 4. Fallback login load without PlayerLifecyclePortLikeCpp loads achievements + criteria,
    //    and reports false if the fallback achievement query fails.
    let (mut fallback_session, _mgr2, _) = build_session_with_player(15202, 80, None);
    fallback_session
        .core_mut()
        .directory
        .achievement_criteria_persistence =
        Some(Arc::clone(&ach_port) as Arc<dyn AchievementCriteriaPersistencePortLikeCpp>);
    let ok = {
        let (state, mut hub) = fallback_session.split_pets_mut();
        state.load_completed_achievements_like_cpp(&mut hub).await
    };
    assert!(ok);
    let fb_achs = fallback_session
        .core()
        .with_owned_player_like_cpp(|p| p.gameplay_state().achievements.clone())
        .unwrap();
    assert_eq!(fb_achs.len(), 1);
    assert_eq!(fb_achs[0].achievement_id, 200);

    *ach_port.load_achievements.lock().unwrap() = Err("db down".into());
    let fail_fb = {
        let (state, mut hub) = fallback_session.split_pets_mut();
        state.load_completed_achievements_like_cpp(&mut hub).await
    };
    assert!(!fail_fb, "fallback load error must return false");
}

#[tokio::test]
async fn apply_glyph_and_remove_glyph_write_through_and_pet_talent_commit_fence() {
    let spell_stores = build_glyph_spell_store(62001, 0, 311);
    let (mut session, _mgr, guid) = build_session_with_player(15203, 80, Some(spell_stores));
    let glyph_port = Arc::new(InMemoryGlyphPetPort::default());
    session
        .core_mut()
        .directory
        .glyph_and_pet_talent_persistence =
        Some(Arc::clone(&glyph_port) as Arc<dyn GlyphAndPetTalentPersistencePortLikeCpp>);

    // 1. Cast SPELL_EFFECT_APPLY_GLYPH (74) -> inscribes glyph 311 in slot 0 & writes through.
    let guid_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let catalogs = CreatureSpawnCatalogsLikeCpp::default();
    let _ = execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut session,
        &guid_gen,
        &catalogs,
        62001,
        guid,
        ObjectGuid::EMPTY,
        SpellCastVisual::default(),
        SpellTargetData::default(),
        SpellCastMetadata::default(),
    )
    .await;

    let inscribed = session
        .core()
        .with_owned_player_like_cpp(|p| {
            p.talent_runtime_like_cpp().glyph_groups_snapshot_like_cpp()
        })
        .unwrap();
    assert_eq!(inscribed[0][0], 311);
    {
        let saves = glyph_port.glyph_saves.lock().unwrap();
        assert_eq!(
            saves.len(),
            1,
            "ApplyGlyph must write through to character_glyphs"
        );
        assert_eq!(saves[0].0, guid.counter() as u64);
        assert_eq!(
            saves[0].1,
            vec![CharacterGlyphPersistRowLikeCpp {
                guid_low: guid.counter() as u64,
                talent_group: 0,
                glyph_slot: 0,
                glyph_id: 311,
            }]
        );
    }

    // 2. Dispatch CMSG_REMOVE_GLYPH (slot 0) -> clears glyph & persists empty vec.
    let handler_catalogs = SessionHandlerCatalogsLikeCpp::default();
    let remove_entry = registered_handler_entries_like_cpp()
        .find(|e| e.opcode == ClientOpcodes::RemoveGlyph)
        .expect("RemoveGlyph must be registered");
    let mut pkt = WorldPacket::new_empty();
    pkt.write_uint8(0);
    pkt.reset_read();
    (remove_entry.handler)(&mut session, &handler_catalogs, pkt).await;

    let cleared = session
        .core()
        .with_owned_player_like_cpp(|p| {
            p.talent_runtime_like_cpp().glyph_groups_snapshot_like_cpp()
        })
        .unwrap();
    assert_eq!(cleared[0][0], 0);
    assert_eq!(glyph_port.glyph_saves.lock().unwrap().len(), 2);
    assert!(glyph_port.glyph_saves.lock().unwrap()[1].1.is_empty());

    // 3. Negative: removing an already-empty slot or out-of-range slot 6 does NOT call DB port.
    for slot in [0u8, 6u8] {
        let mut bad_pkt = WorldPacket::new_empty();
        bad_pkt.write_uint8(slot);
        bad_pkt.reset_read();
        (remove_entry.handler)(&mut session, &handler_catalogs, bad_pkt).await;
    }
    assert_eq!(
        glyph_port.glyph_saves.lock().unwrap().len(),
        2,
        "already-empty or out-of-range RemoveGlyph must not trigger DB write"
    );

    // 4. Negative: level-10 player casting SPELL_EFFECT_APPLY_GLYPH for slot 0 (min level 15)
    //    neither inscribes nor calls DB port.
    let low_stores = build_glyph_spell_store(62001, 0, 311);
    let (mut low_session, _mgr_low, low_guid) =
        build_session_with_player(15204, 10, Some(low_stores));
    low_session
        .core_mut()
        .directory
        .glyph_and_pet_talent_persistence =
        Some(Arc::clone(&glyph_port) as Arc<dyn GlyphAndPetTalentPersistencePortLikeCpp>);
    let _ = execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut low_session,
        &guid_gen,
        &catalogs,
        62001,
        low_guid,
        ObjectGuid::EMPTY,
        SpellCastVisual::default(),
        SpellTargetData::default(),
        SpellCastMetadata::default(),
    )
    .await;
    assert_eq!(
        glyph_port.glyph_saves.lock().unwrap().len(),
        2,
        "under-level ApplyGlyph must not write to character_glyphs"
    );

    // 5. Pet talent reset COMMIT fence: rollback leaves state intact; commit clears and persists.
    let mut pet_talents = PetTalentStateLikeCpp::default();
    assert!(
        pet_talents
            .learn_talent_rank_like_cpp(2100, 1, 53401, 80, false)
            .is_some()
    );
    let retained = vec![PetSpellPersistRowLikeCpp {
        spell_id: 17253,
        active: 0x81,
    }];
    let port_dyn: Arc<dyn GlyphAndPetTalentPersistencePortLikeCpp> = glyph_port.clone();

    *glyph_port.fail_pet_reset.lock().unwrap() = true;
    let (removed_rb, outcome_rb) = reset_pet_talents_and_persist_like_cpp(
        77,
        &mut pet_talents,
        retained.clone(),
        true,
        Some(&port_dyn),
    )
    .await;
    assert!(
        removed_rb.is_empty(),
        "rollback must not report removed spells"
    );
    assert!(matches!(
        outcome_rb,
        Some(ArenaPetPersistenceOutcomeLikeCpp::DefinitelyRolledBack { .. })
    ));
    assert_eq!(
        pet_talents.spent_points_like_cpp(),
        1,
        "rollback must keep pet talents"
    );
    assert_eq!(
        pet_talents.reset_count, 0,
        "rollback must not increment reset_count"
    );

    *glyph_port.fail_pet_reset.lock().unwrap() = false;
    let (removed_ok, outcome_ok) = reset_pet_talents_and_persist_like_cpp(
        77,
        &mut pet_talents,
        retained.clone(),
        true,
        Some(&port_dyn),
    )
    .await;
    assert_eq!(removed_ok, vec![53401]);
    assert_eq!(
        outcome_ok,
        Some(ArenaPetPersistenceOutcomeLikeCpp::Committed)
    );
    assert_eq!(pet_talents.spent_points_like_cpp(), 0);
    assert_eq!(pet_talents.reset_count, 1);
    let resets = glyph_port.pet_resets.lock().unwrap();
    assert_eq!(resets.len(), 2);
    assert_eq!(resets[1], (77, retained));
}
