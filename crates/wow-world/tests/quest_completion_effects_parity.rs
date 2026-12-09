// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Production-linked integration tests for `#1368` compiled WITHOUT `cfg(test)`
//! or `test-fixtures`:
//! - `Player::UpdateAreaDependentAuras` (`Player.cpp:24981-24999`): runs
//!   `SpellInfo::CheckLocation` (`SpellInfo.cpp:1970-2052`) removal pass
//!   (`RequiredAreasID` + `AreaGroupMember`, `SPELL_ATTR4_ONLY_FLYING_AREAS` +
//!   `SPELL_AURA_MOUNT_RESTRICTIONS`, `SPELL_ATTR6_NOT_IN_RAID_INSTANCES`,
//!   `SPELL_ATTR8_REMOVE_OUTSIDE_DUNGEONS_AND_RAIDS`,
//!   `SPELL_ATTR8_NOT_IN_BATTLEGROUND`, and `spell_area` bounds) BEFORE
//!   autocasting subzone `SPELL_AREA_FLAG_AUTOCAST` auras.
//! - `Player::UpdateQuestObjectiveProgress` (`Player.cpp:16301-16340`): fires
//!   `CompletionEffect.GameEventId`, then `SpellId`, then `ConversationId`
//!   (instantiating canonical `wow_entities::Conversation`), then `CompleteQuest`,
//!   then `UpdateZoneAuras` — including when an objective with a deferred
//!   `SpellId` leaves a multi-objective quest incomplete.

use std::sync::{Arc, Mutex};

use wow_constants::DeathState;
use wow_constants::quest::{
    QUEST_OBJECTIVE_AREATRIGGER_LIKE_CPP, QUEST_STATUS_COMPLETE_LIKE_CPP,
    QUEST_STATUS_INCOMPLETE_LIKE_CPP,
};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::map::{MAP_BATTLEGROUND, MAP_COMMON, MAP_RAID, MAP_SCENARIO};
use wow_data::quest::{
    QUEST_ITEM_DROP_COUNT, QUEST_REWARD_CHOICES_COUNT, QUEST_REWARD_CURRENCY_COUNT,
    QUEST_REWARD_DISPLAY_SPELL_COUNT, QUEST_REWARD_ITEM_COUNT, QUEST_REWARD_REPUTATIONS_COUNT,
    QuestObjective, QuestObjectiveAction, QuestStore, QuestTemplate,
};
use wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA;
use wow_data::spell::{SpellEffectInfo, SpellInfo};
use wow_data::spell_db2::{
    SpellCastTimesStore, SpellCastingRequirementsEntry, SpellCastingRequirementsStore,
    SpellCategoriesEntry, SpellCategoriesStore, SpellCooldownsStore, SpellEffectDb2Entry,
    SpellEffectDb2Store, SpellInterruptsStore, SpellMiscEntry, SpellMiscStore,
    SpellPowerDifficultyStore, SpellPowerStore, SpellShapeshiftStore,
};
use wow_data::{
    AreaTableEntry, AreaTableStore, DifficultyStore, EffectiveCoreSpellDb2StoresLikeCpp,
    GENDER_NONE_LIKE_CPP, MapEntry, MapStore, SPELL_AREA_FLAG_AUTOCAST_LIKE_CPP,
    SpellAreaRowLikeCpp, SpellAreaStoreLikeCpp, SpellDurationEntry, SpellDurationStore,
};
use wow_entities::{MapObjectRecord, Player, PlayerQuestStatusRecord, SpellCastMetadata};
use wow_map::{MapManager, PlayerHandle};
use wow_world::session::WorldSession;
use wow_world::session::registry::build_dispatch_table;
use wow_world_core::session::{SessionHubHostLikeCpp, SessionState};
use wow_world_entities::{CreatureSpawnCatalogsLikeCpp, ResurrectionOperationCatalogs};
use wow_world_instances::AreaTriggerHostLikeCpp;
use wow_world_quest::QuestSessionHostLikeCpp;

const SPELL_ATTR4_ONLY_FLYING_AREAS: u32 = 0x0400_0000;
const SPELL_ATTR6_NOT_IN_RAID_INSTANCES: u32 = 0x0000_0800;
const SPELL_ATTR8_REMOVE_OUTSIDE_DUNGEONS_AND_RAIDS: u32 = 0x0000_0004;
const SPELL_ATTR8_NOT_IN_BATTLEGROUND: u32 = 0x1000_0000;
const SPELL_AURA_DUMMY: i32 = 4;
const SPELL_AURA_MOUNT_RESTRICTIONS: i32 = 336;

const ZONE_ID: u32 = 12;
const AREA_SUBZONE_ALLOWED: u32 = 87;
const AREA_SUBZONE_OTHER: u32 = 99;
const AREA_GROUP_ALLOWED: u16 = 50;

const SPELL_REQUIRED_AREA: i32 = 70001;
const SPELL_FLYING_ONLY: i32 = 70002;
const SPELL_MOUNT_RESTRICT_ALLOW_FLY: i32 = 70003;
const SPELL_NOT_IN_RAID: i32 = 70004;
const SPELL_DUNGEON_ONLY: i32 = 70005;
const SPELL_NOT_IN_BG: i32 = 70006;
const SPELL_AREA_OLD_QUEST: i32 = 70007;
const SPELL_AREA_NEW_AUTOCAST: i32 = 70008;
const SPELL_COMPLETION_EFFECT: i32 = 70009;

fn build_quest(id: u32, objectives: Vec<QuestObjective>) -> QuestTemplate {
    QuestTemplate {
        id,
        quest_type: 2,
        quest_level: 1,
        quest_max_scaling_level: 0,
        quest_package_id: 0,
        min_level: 1,
        quest_sort_id: 0,
        quest_info_id: 0,
        suggested_group_num: 0,
        reward_next_quest: 0,
        reward_xp_difficulty: 0,
        reward_xp_multiplier: 1.0,
        reward_money_difficulty: 0,
        reward_money_multiplier: 1.0,
        reward_bonus_money: 0,
        reward_display_spell: [0; QUEST_REWARD_DISPLAY_SPELL_COUNT],
        reward_spell: 0,
        reward_honor: 0,
        reward_title_id: 0,
        reward_skill_line_id: 0,
        reward_skill_points: 0,
        reward_mail_template_id: 0,
        reward_mail_delay_secs: 0,
        reward_mail_sender_entry: 0,
        reward_faction_ids: [0; QUEST_REWARD_REPUTATIONS_COUNT],
        reward_faction_values: [0; QUEST_REWARD_REPUTATIONS_COUNT],
        reward_faction_overrides: [0; QUEST_REWARD_REPUTATIONS_COUNT],
        reward_faction_cap_in: [0; QUEST_REWARD_REPUTATIONS_COUNT],
        reward_faction_flags: 0,
        source_item_id: 0,
        source_item_count: 0,
        source_spell_id: 0,
        limit_time_secs: 0,
        expansion: 0,
        flags: 0,
        flags_ex: 0,
        flags_ex2: 0,
        special_flags: 0,
        event_id_for_quest: 0,
        reward_items: [0; QUEST_REWARD_ITEM_COUNT],
        reward_amounts: [0; QUEST_REWARD_ITEM_COUNT],
        reward_currencies: [0; QUEST_REWARD_CURRENCY_COUNT],
        reward_currency_amounts: [0; QUEST_REWARD_CURRENCY_COUNT],
        item_drop: [0; QUEST_ITEM_DROP_COUNT],
        item_drop_quantity: [0; QUEST_ITEM_DROP_COUNT],
        log_title: String::new(),
        log_description: String::new(),
        quest_description: String::new(),
        area_description: String::new(),
        quest_completion_log: String::new(),
        objectives,
        allowable_races: 0,
        allowable_classes: 0,
        max_level: 0,
        prev_quest_id: 0,
        next_quest_id: 0,
        exclusive_group: 0,
        breadcrumb_for_quest_id: 0,
        dependent_previous_quests: Vec::new(),
        dependent_breadcrumb_quests: Vec::new(),
        required_min_rep_faction: 0,
        required_min_rep_value: 0,
        required_max_rep_faction: 0,
        required_max_rep_value: 0,
        required_skill_id: 0,
        required_skill_points: 0,
        reward_choice_items: [(0, 0); QUEST_REWARD_CHOICES_COUNT],
        reward_choice_item_types: [0; QUEST_REWARD_CHOICES_COUNT],
    }
}

fn build_spell_area_store(
    rows: impl IntoIterator<Item = SpellAreaRowLikeCpp>,
) -> Arc<SpellAreaStoreLikeCpp> {
    let outcome = SpellAreaStoreLikeCpp::from_rows_like_cpp(rows, |_| true, |_| true, |_| true);
    assert!(
        outcome.errors.is_empty(),
        "spell_area test rows must load cleanly: {:?}",
        outcome.errors
    );
    Arc::new(outcome.store)
}

fn build_spell_store() -> Arc<wow_data::SpellStore> {
    let specs: &[(i32, i32, i32, [u32; 15], u16)] = &[
        (
            SPELL_REQUIRED_AREA,
            SPELL_AURA_DUMMY,
            0,
            [0; 15],
            AREA_GROUP_ALLOWED,
        ),
        (
            SPELL_FLYING_ONLY,
            SPELL_AURA_DUMMY,
            0,
            {
                let mut attrs = [0; 15];
                attrs[4] = SPELL_ATTR4_ONLY_FLYING_AREAS;
                attrs
            },
            0,
        ),
        (
            SPELL_MOUNT_RESTRICT_ALLOW_FLY,
            SPELL_AURA_MOUNT_RESTRICTIONS,
            0x02,
            [0; 15],
            0,
        ),
        (
            SPELL_NOT_IN_RAID,
            SPELL_AURA_DUMMY,
            0,
            {
                let mut attrs = [0; 15];
                attrs[6] = SPELL_ATTR6_NOT_IN_RAID_INSTANCES;
                attrs
            },
            0,
        ),
        (
            SPELL_DUNGEON_ONLY,
            SPELL_AURA_DUMMY,
            0,
            {
                let mut attrs = [0; 15];
                attrs[8] = SPELL_ATTR8_REMOVE_OUTSIDE_DUNGEONS_AND_RAIDS;
                attrs
            },
            0,
        ),
        (
            SPELL_NOT_IN_BG,
            SPELL_AURA_DUMMY,
            0,
            {
                let mut attrs = [0; 15];
                attrs[8] = SPELL_ATTR8_NOT_IN_BATTLEGROUND;
                attrs
            },
            0,
        ),
        (SPELL_AREA_OLD_QUEST, SPELL_AURA_DUMMY, 0, [0; 15], 0),
        (SPELL_AREA_NEW_AUTOCAST, SPELL_AURA_DUMMY, 0, [0; 15], 0),
        (SPELL_COMPLETION_EFFECT, SPELL_AURA_DUMMY, 0, [0; 15], 0),
    ];

    let mut store = wow_world_test_support::spell_catalog::canonical_spell_store(
        specs.iter().map(|&(id, _, _, _, _)| (id as u32, 0u8)),
    );
    let mut categories = Vec::new();
    let mut misc = Vec::new();
    let mut effects = Vec::new();
    let mut casting_reqs = Vec::new();

    for (idx, &(spell_id, aura_type, misc1, attrs, req_area_group)) in specs.iter().enumerate() {
        let row_id = (idx + 1) as u32;
        store.insert(
            spell_id,
            SpellInfo {
                spell_id,
                cast_time_ms: 0,
                cooldown_ms: 0,
                recovery_time_ms: 0,
                effect_type: SPELL_EFFECT_APPLY_AURA,
                effect_base_points: 0,
                effect_bonus_coefficient: 0.0,
                aura_type: Some(aura_type),
                display_flags: 0,
                requires_spell_focus: 0,
                power_costs: Vec::new(),
                effects: vec![SpellEffectInfo {
                    effect_index: 0,
                    effect: SPELL_EFFECT_APPLY_AURA,
                    effect_aura: aura_type,
                    effect_misc_value_1: misc1,
                    ..Default::default()
                }],
            },
        );
        categories.push(SpellCategoriesEntry {
            id: row_id,
            spell_id: spell_id as u32,
            difficulty_id: 0,
            category: 0,
            defense_type: 0,
            dispel_type: 0,
            mechanic: 0,
            prevention_type: 0,
            start_recovery_category: 0,
            charge_category: 0,
        });
        misc.push(SpellMiscEntry {
            id: row_id,
            spell_id: spell_id as u32,
            difficulty_id: 0,
            attributes: attrs.map(|v| v as i32),
            casting_time_index: 0,
            duration_index: 21,
            range_index: 1,
            school_mask: 1,
            ..Default::default()
        });
        effects.push(SpellEffectDb2Entry {
            id: row_id,
            spell_id: spell_id as u32,
            difficulty_id: 0,
            effect_index: 0,
            effect: SPELL_EFFECT_APPLY_AURA,
            effect_aura: aura_type as i16,
            effect_amplitude: 0.0,
            effect_attributes: 0,
            effect_aura_period: 0,
            effect_bonus_coefficient: 0.0,
            effect_chain_amplitude: 0.0,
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
            effect_base_points: 0,
            effect_die_sides: 0,
            effect_misc_value: [misc1, 0],
            effect_radius_index: [0; 2],
            effect_spell_class_mask: [0; 4],
            implicit_target: [1, 0],
        });
        if req_area_group != 0 {
            casting_reqs.push(SpellCastingRequirementsEntry {
                id: row_id,
                spell_id,
                facing_caster_flags: 0,
                min_faction_id: 0,
                min_reputation: 0,
                required_areas_id: req_area_group,
                required_aura_vision: 0,
                requires_spell_focus: 0,
            });
        }
    }

    Arc::new(
        store.hydrate_effective_core_db2_like_cpp(EffectiveCoreSpellDb2StoresLikeCpp::new(
            SpellCategoriesStore::from_entries(categories),
            SpellMiscStore::from_entries(misc),
            SpellEffectDb2Store::from_entries(effects),
            SpellShapeshiftStore::from_entries([]),
            SpellInterruptsStore::from_entries([]),
            SpellCastTimesStore::from_entries([]),
            SpellCooldownsStore::from_entries([]),
            SpellCastingRequirementsStore::from_entries(casting_reqs),
            SpellPowerStore::from_entries([]),
            SpellPowerDifficultyStore::from_entries([]),
        )),
    )
}

fn build_area_table_store() -> Arc<AreaTableStore> {
    Arc::new(
        AreaTableStore::from_entries([
            AreaTableEntry {
                id: ZONE_ID,
                continent_id: 0,
                parent_area_id: 0,
                area_bit: 1,
                exploration_level: 1,
                mount_flags: 0,
                flags: 0,
            },
            AreaTableEntry {
                id: AREA_SUBZONE_ALLOWED,
                continent_id: 0,
                parent_area_id: ZONE_ID as u16,
                area_bit: 2,
                exploration_level: 1,
                mount_flags: 0, // no flying by default
                flags: 0,
            },
            AreaTableEntry {
                id: AREA_SUBZONE_OTHER,
                continent_id: 0,
                parent_area_id: 0,
                area_bit: 3,
                exploration_level: 1,
                mount_flags: 0x02, // AllowFlyingMounts
                flags: 0,
            },
        ])
        .with_area_group_members_like_cpp([(AREA_GROUP_ALLOWED, ZONE_ID)]),
    )
}

fn build_map_store() -> Arc<MapStore> {
    Arc::new(MapStore::from_entries([
        MapEntry {
            id: 0,
            instance_type: MAP_COMMON,
            expansion_id: 0,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        },
        MapEntry {
            id: 631,
            instance_type: MAP_RAID,
            expansion_id: 2,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        },
        MapEntry {
            id: 489,
            instance_type: MAP_BATTLEGROUND,
            expansion_id: 0,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        },
        MapEntry {
            id: 1000,
            instance_type: MAP_SCENARIO,
            expansion_id: 2,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        },
    ]))
}

struct QuestEffectsFixture {
    session: WorldSession,
    manager: Arc<Mutex<MapManager>>,
    handle: PlayerHandle,
    player_guid: ObjectGuid,
    position: Position,
}

impl QuestEffectsFixture {
    fn new(map_id: u32, zone_id: u32, area_id: u32, position: Position) -> Self {
        let (_packet_tx, packet_rx) = flume::bounded(16);
        let (send_tx, _send_rx) = flume::unbounded();
        let mut session = WorldSession::new(
            77,
            "QuestEffectTester".into(),
            0,
            2,
            2,
            54261,
            vec![],
            "enUS".into(),
            packet_rx,
            send_tx,
            build_dispatch_table(),
        );

        let player_guid = ObjectGuid::create_player(1, 9001);
        let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
        let handle = {
            let mut mgr = manager.lock().unwrap();
            let map = mgr.create_world_map(map_id, 0);
            let mut player = Player::new(Some(1), false);
            player
                .unit_mut()
                .world_mut()
                .object_mut()
                .create(player_guid);
            player.unit_mut().world_mut().set_map(map_id, 0).unwrap();
            player.unit_mut().world_mut().relocate(position);
            player.unit_mut().world_mut().object_mut().add_to_world();
            player.unit_mut().set_death_state(DeathState::Alive);
            player.unit_mut().set_max_health(1000);
            player.unit_mut().set_health(1000);
            player.unit_mut().set_level(80);
            player.unit_mut().set_race(1);
            player.unit_mut().set_class(1);
            player
                .unit_mut()
                .world_mut()
                .set_zone_and_area(zone_id, area_id);
            player
                .gameplay_state_mut()
                .world_local
                .set_zone_area_like_cpp(zone_id, area_id);
            player
                .gameplay_state_mut()
                .world_local
                .set_zone_area_authority_like_cpp(true);
            map.map_mut()
                .insert_map_object_record(MapObjectRecord::new_player(player).unwrap())
                .unwrap();
            mgr.adopt_active_player_like_cpp(player_guid).unwrap()
        };

        session.set_canonical_map_manager(Arc::clone(&manager));
        {
            let core = SessionHubHostLikeCpp::core_mut(&mut session);
            core.player_guid = Some(player_guid);
            core.player_handle_like_cpp = Some(handle);
            core.current_map_id = map_id as u16;
        }
        SessionHubHostLikeCpp::hub_mut(&mut session)
            .set_player_zone_area_like_cpp(zone_id, area_id);
        session.set_state(SessionState::LoggedIn);
        session.set_spell_store(build_spell_store());
        session.set_spell_duration_store(Arc::new(SpellDurationStore::from_entries([
            SpellDurationEntry {
                id: 21,
                duration: -1,
                duration_per_level: 0,
                max_duration: -1,
            },
        ])));
        session.set_area_table_store(build_area_table_store());
        session.set_map_store(build_map_store());
        session.set_difficulty_store(Arc::new(DifficultyStore::from_entries([])));
        session.set_creature_spawn_catalogs_like_cpp(Arc::new(
            CreatureSpawnCatalogsLikeCpp::empty_like_cpp(),
        ));

        Self {
            session,
            manager,
            handle,
            player_guid,
            position,
        }
    }

    async fn install_aura(&mut self, spell_id: i32) {
        let generator = ObjectGuidGenerator::new(HighGuid::Item, 1);
        let spawns = CreatureSpawnCatalogsLikeCpp::empty_like_cpp();
        wow_world_spell::execute_server_triggered_spell_like_cpp(
            &mut self.session,
            &generator,
            &spawns,
            spell_id,
            self.player_guid,
            SpellCastMetadata {
                cast_flags: 1,
                trigger_cast_flags_like_cpp: wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP,
                ..Default::default()
            },
        )
        .await
        .expect("install_aura triggered spell should succeed");
        assert!(
            self.has_aura(spell_id),
            "install_aura must apply aura {spell_id}"
        );
    }

    fn has_aura(&self, spell_id: i32) -> bool {
        self.session
            .hub_ref()
            .player_has_visible_aura_spell_like_cpp(spell_id)
            .unwrap_or(false)
    }

    fn move_zone_area(&mut self, zone_id: u32, area_id: u32) {
        SessionHubHostLikeCpp::hub_mut(&mut self.session)
            .set_player_zone_area_like_cpp(zone_id, area_id);
        self.manager
            .lock()
            .unwrap()
            .with_player_mut_like_cpp(self.handle, |player| {
                player
                    .gameplay_state_mut()
                    .world_local
                    .set_zone_area_authority_like_cpp(true);
            })
            .unwrap();
    }

    fn set_quest_status(&mut self, quest_id: u32, status: u8, counts: Vec<i32>) {
        self.manager
            .lock()
            .unwrap()
            .with_player_mut_like_cpp(self.handle, |player| {
                player.gameplay_state_mut().quests.insert_status_like_cpp(
                    quest_id,
                    PlayerQuestStatusRecord {
                        quest_id,
                        status,
                        explored: false,
                        accept_time_secs: 0,
                        end_time_secs: 0,
                        slot: 0,
                        objective_counts: counts,
                    },
                );
                player
                    .gameplay_state_mut()
                    .quests
                    .set_status_authority_complete_like_cpp(true);
                let _ = player.set_quest_slot_like_cpp(0, quest_id);
            })
            .unwrap();
    }
}

#[tokio::test]
async fn update_area_dependent_auras_runs_check_location_removal_before_autocast_like_cpp() {
    let generator = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let spawns = CreatureSpawnCatalogsLikeCpp::empty_like_cpp();
    let catalogs = ResurrectionOperationCatalogs {
        item_guid_generator: &generator,
        creature_spawns: &spawns,
        graveyards: None,
    };

    // 1. World map (MAP_COMMON): RequiredAreasID matches AREA_SUBZONE_ALLOWED (child of ZONE_ID),
    //    SPELL_ATTR8_REMOVE_OUTSIDE_DUNGEONS_AND_RAIDS fails on MAP_COMMON,
    //    SPELL_ATTR4_ONLY_FLYING_AREAS stays while SPELL_AURA_MOUNT_RESTRICTIONS grants flying (0x02),
    //    and spell_area row whose quest status no longer fits is removed BEFORE new autocast aura runs.
    let mut fx = QuestEffectsFixture::new(
        0,
        ZONE_ID,
        AREA_SUBZONE_ALLOWED,
        Position::new(10.0, 20.0, 3.0, 1.5),
    );
    let quest_id = 5001;
    fx.set_quest_status(quest_id, QUEST_STATUS_COMPLETE_LIKE_CPP, vec![1]);
    fx.session.set_spell_area_store(build_spell_area_store([
        SpellAreaRowLikeCpp {
            spell_id: SPELL_AREA_OLD_QUEST as u32,
            area_id: AREA_SUBZONE_ALLOWED,
            quest_start: quest_id,
            quest_start_status: 1 << QUEST_STATUS_INCOMPLETE_LIKE_CPP,
            quest_end: 0,
            quest_end_status: 0,
            aura_spell: 0,
            race_mask: 0,
            gender: GENDER_NONE_LIKE_CPP,
            flags: 0,
        },
        SpellAreaRowLikeCpp {
            spell_id: SPELL_AREA_NEW_AUTOCAST as u32,
            area_id: AREA_SUBZONE_ALLOWED,
            quest_start: quest_id,
            quest_start_status: 1 << QUEST_STATUS_COMPLETE_LIKE_CPP,
            quest_end: 0,
            quest_end_status: 0,
            aura_spell: 0,
            race_mask: 0,
            gender: GENDER_NONE_LIKE_CPP,
            flags: SPELL_AREA_FLAG_AUTOCAST_LIKE_CPP,
        },
    ]));

    fx.install_aura(SPELL_REQUIRED_AREA).await;
    fx.install_aura(SPELL_FLYING_ONLY).await;
    fx.install_aura(SPELL_MOUNT_RESTRICT_ALLOW_FLY).await;
    fx.install_aura(SPELL_DUNGEON_ONLY).await;
    fx.install_aura(SPELL_AREA_OLD_QUEST).await;

    wow_world_application::update_area_dependent_auras_like_cpp(&mut fx.session, catalogs)
        .await
        .expect("update_area_dependent_auras should succeed");

    assert!(
        fx.has_aura(SPELL_REQUIRED_AREA),
        "RequiredAreasID aura must remain in child area of matching AreaGroup"
    );
    assert!(
        fx.has_aura(SPELL_FLYING_ONLY),
        "SPELL_ATTR4_ONLY_FLYING_AREAS must remain when SPELL_AURA_MOUNT_RESTRICTIONS grants AllowFlyingMounts"
    );
    assert!(
        !fx.has_aura(SPELL_DUNGEON_ONLY),
        "SPELL_ATTR8_REMOVE_OUTSIDE_DUNGEONS_AND_RAIDS must be removed on MAP_COMMON"
    );
    assert!(
        !fx.has_aura(SPELL_AREA_OLD_QUEST),
        "spell_area aura failing quest-status check must be removed by CheckLocation"
    );
    assert!(
        fx.has_aura(SPELL_AREA_NEW_AUTOCAST),
        "eligible subzone SPELL_AREA_FLAG_AUTOCAST aura must be cast after CheckLocation removals"
    );

    // Move out of AREA_GROUP_ALLOWED and remove mount-restriction override:
    // SPELL_REQUIRED_AREA must be removed, while SPELL_FLYING_ONLY stays in AREA_SUBZONE_OTHER (mount_flags=0x02).
    fx.move_zone_area(AREA_SUBZONE_OTHER, AREA_SUBZONE_OTHER);
    let removed = wow_world_spell::remove_represented_auras_due_to_spell_like_cpp(
        &mut fx.session,
        SPELL_MOUNT_RESTRICT_ALLOW_FLY,
    );
    assert_eq!(
        removed, 1,
        "mount-restriction override aura must be removed"
    );
    wow_world_application::update_area_dependent_auras_like_cpp(&mut fx.session, catalogs)
        .await
        .expect("second update_area_dependent_auras should succeed");
    assert!(
        !fx.has_aura(SPELL_REQUIRED_AREA),
        "RequiredAreasID aura must be removed when outside AreaGroupMember"
    );
    assert!(
        fx.has_aura(SPELL_FLYING_ONLY),
        "SPELL_ATTR4_ONLY_FLYING_AREAS must remain in flying-allowed AreaTable entry"
    );

    // Move back to non-flying AREA_SUBZONE_ALLOWED without mount-restriction override:
    // SPELL_FLYING_ONLY must now be removed.
    fx.move_zone_area(ZONE_ID, AREA_SUBZONE_ALLOWED);
    wow_world_application::update_area_dependent_auras_like_cpp(&mut fx.session, catalogs)
        .await
        .expect("third update_area_dependent_auras should succeed");
    assert!(
        !fx.has_aura(SPELL_FLYING_ONLY),
        "SPELL_ATTR4_ONLY_FLYING_AREAS must be removed in non-flying area without override"
    );

    // 2. Raid map (631): SPELL_ATTR6_NOT_IN_RAID_INSTANCES must be removed,
    //    while SPELL_ATTR8_REMOVE_OUTSIDE_DUNGEONS_AND_RAIDS stays (raid is a dungeon).
    let mut raid_fx = QuestEffectsFixture::new(
        631,
        ZONE_ID,
        AREA_SUBZONE_ALLOWED,
        Position::new(0.0, 0.0, 0.0, 0.0),
    );
    raid_fx
        .session
        .set_spell_area_store(Arc::new(SpellAreaStoreLikeCpp::default()));
    raid_fx.install_aura(SPELL_NOT_IN_RAID).await;
    raid_fx.install_aura(SPELL_DUNGEON_ONLY).await;
    wow_world_application::update_area_dependent_auras_like_cpp(&mut raid_fx.session, catalogs)
        .await
        .expect("raid update_area_dependent_auras should succeed");
    assert!(!raid_fx.has_aura(SPELL_NOT_IN_RAID));
    assert!(raid_fx.has_aura(SPELL_DUNGEON_ONLY));

    // 3. Battleground map (489): SPELL_ATTR8_NOT_IN_BATTLEGROUND must be removed.
    let mut bg_fx = QuestEffectsFixture::new(
        489,
        ZONE_ID,
        AREA_SUBZONE_ALLOWED,
        Position::new(0.0, 0.0, 0.0, 0.0),
    );
    bg_fx
        .session
        .set_spell_area_store(Arc::new(SpellAreaStoreLikeCpp::default()));
    bg_fx.install_aura(SPELL_NOT_IN_BG).await;
    wow_world_application::update_area_dependent_auras_like_cpp(&mut bg_fx.session, catalogs)
        .await
        .expect("bg update_area_dependent_auras should succeed");
    assert!(!bg_fx.has_aura(SPELL_NOT_IN_BG));
}

#[tokio::test]
async fn quest_objective_completion_effects_fire_game_event_spell_conversation_and_zone_auras_in_cpp_order()
 {
    let generator = ObjectGuidGenerator::new(HighGuid::Item, 1);

    // Scenario A: Inline completion effect (GameEventId + ConversationId + UpdateZoneAuras, no SpellId)
    // on a Scenario map (id 1000) to also verify instanceable=true, is_scenario=true.
    let pos = Position::new(123.5, 456.25, 12.0, 2.5);
    let mut fx = QuestEffectsFixture::new(1000, ZONE_ID, AREA_SUBZONE_ALLOWED, pos);
    let quest_inline = build_quest(
        6101,
        vec![QuestObjective {
            id: 9101,
            quest_id: 6101,
            obj_type: QUEST_OBJECTIVE_AREATRIGGER_LIKE_CPP,
            order: 0,
            storage_index: 0,
            object_id: 4401,
            amount: 1,
            flags: 0,
            flags2: 0,
            progress_bar_weight: 0.0,
            completion_effect: Some(QuestObjectiveAction {
                game_event_id: Some(7701),
                spell_id: None,
                conversation_id: Some(8801),
                update_phase_shift: false,
                update_zone_auras: true,
            }),
            description: String::new(),
        }],
    );
    fx.session
        .set_quest_store(Arc::new(QuestStore::from_template_rows_like_cpp(vec![
            quest_inline,
        ])));
    fx.session.set_spell_area_store(build_spell_area_store([
        SpellAreaRowLikeCpp {
            spell_id: SPELL_AREA_OLD_QUEST as u32,
            area_id: AREA_SUBZONE_ALLOWED,
            quest_start: 6101,
            quest_start_status: 1 << QUEST_STATUS_INCOMPLETE_LIKE_CPP,
            quest_end: 0,
            quest_end_status: 0,
            aura_spell: 0,
            race_mask: 0,
            gender: GENDER_NONE_LIKE_CPP,
            flags: 0,
        },
        SpellAreaRowLikeCpp {
            spell_id: SPELL_AREA_NEW_AUTOCAST as u32,
            area_id: AREA_SUBZONE_ALLOWED,
            quest_start: 6101,
            quest_start_status: 1 << QUEST_STATUS_COMPLETE_LIKE_CPP,
            quest_end: 0,
            quest_end_status: 0,
            aura_spell: 0,
            race_mask: 0,
            gender: GENDER_NONE_LIKE_CPP,
            flags: SPELL_AREA_FLAG_AUTOCAST_LIKE_CPP,
        },
    ]));
    fx.set_quest_status(6101, QUEST_STATUS_INCOMPLETE_LIKE_CPP, vec![0]);
    fx.install_aura(SPELL_AREA_OLD_QUEST).await;

    fx.session
        .handle_area_trigger_quest_explore_like_cpp(&generator, 4401)
        .await;

    let events = fx
        .session
        .quest_state()
        .quest_objective_game_event_triggers_like_cpp();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].quest_id, 6101);
    assert_eq!(events[0].objective_id, 9101);
    assert_eq!(events[0].game_event_id, 7701);
    assert_eq!(events[0].source_guid, fx.player_guid);
    assert_eq!(events[0].map_id, 1000);
    assert!(events[0].instanceable);
    assert!(events[0].is_scenario);

    let convs = fx
        .session
        .quest_state()
        .quest_objective_conversation_triggers_like_cpp();
    assert_eq!(convs.len(), 1);
    assert_eq!(convs[0].quest_id, 6101);
    assert_eq!(convs[0].objective_id, 9101);
    assert_eq!(convs[0].conversation_id, 8801);
    assert_eq!(convs[0].creator_guid, fx.player_guid);
    assert_eq!(convs[0].private_owner_guid, fx.player_guid);
    assert_eq!(convs[0].position, fx.position);
    assert_eq!(convs[0].conversation.world().object().entry(), 8801);
    assert_eq!(convs[0].conversation.creator_guid(), fx.player_guid);
    assert_eq!(convs[0].conversation.stationary_position(), fx.position);

    assert!(
        !fx.has_aura(SPELL_AREA_OLD_QUEST),
        "UpdateZoneAuras CheckLocation pass must remove stale quest-incomplete aura"
    );
    assert!(
        fx.has_aura(SPELL_AREA_NEW_AUTOCAST),
        "UpdateZoneAuras must autocast new quest-complete aura"
    );

    // Scenario B: Deferred SpellId + GameEventId + ConversationId + UpdateZoneAuras on a
    // 2-objective quest where only objective 1 completes (quest remains INCOMPLETE).
    // Verifies GameEvent fires, SpellId executes (applying SPELL_COMPLETION_EFFECT),
    // Conversation fires after SpellId, AND UpdateZoneAuras still runs even though CompleteQuest returned false.
    let mut fx2 = QuestEffectsFixture::new(0, ZONE_ID, AREA_SUBZONE_ALLOWED, pos);
    let quest_deferred = build_quest(
        6102,
        vec![
            QuestObjective {
                id: 9102,
                quest_id: 6102,
                obj_type: QUEST_OBJECTIVE_AREATRIGGER_LIKE_CPP,
                order: 0,
                storage_index: 0,
                object_id: 4402,
                amount: 1,
                flags: 0,
                flags2: 0,
                progress_bar_weight: 0.0,
                completion_effect: Some(QuestObjectiveAction {
                    game_event_id: Some(7702),
                    spell_id: Some(SPELL_COMPLETION_EFFECT as u32),
                    conversation_id: Some(8802),
                    update_phase_shift: false,
                    update_zone_auras: true,
                }),
                description: String::new(),
            },
            QuestObjective {
                id: 9103,
                quest_id: 6102,
                obj_type: QUEST_OBJECTIVE_AREATRIGGER_LIKE_CPP,
                order: 1,
                storage_index: 1,
                object_id: 4403,
                amount: 1,
                flags: 0,
                flags2: 0,
                progress_bar_weight: 0.0,
                completion_effect: None,
                description: String::new(),
            },
        ],
    );
    fx2.session
        .set_quest_store(Arc::new(QuestStore::from_template_rows_like_cpp(vec![
            quest_deferred,
        ])));
    fx2.session
        .set_spell_area_store(build_spell_area_store([SpellAreaRowLikeCpp {
            spell_id: SPELL_AREA_NEW_AUTOCAST as u32,
            area_id: AREA_SUBZONE_ALLOWED,
            quest_start: 6102,
            quest_start_status: 1 << QUEST_STATUS_INCOMPLETE_LIKE_CPP,
            quest_end: 0,
            quest_end_status: 0,
            aura_spell: SPELL_COMPLETION_EFFECT,
            race_mask: 0,
            gender: GENDER_NONE_LIKE_CPP,
            flags: SPELL_AREA_FLAG_AUTOCAST_LIKE_CPP,
        }]));
    fx2.set_quest_status(6102, QUEST_STATUS_INCOMPLETE_LIKE_CPP, vec![0, 0]);

    fx2.session
        .handle_area_trigger_quest_explore_like_cpp(&generator, 4402)
        .await;

    let events2 = fx2
        .session
        .quest_state()
        .quest_objective_game_event_triggers_like_cpp();
    assert_eq!(events2.len(), 1);
    assert_eq!(events2[0].game_event_id, 7702);
    assert!(!events2[0].instanceable);
    assert!(!events2[0].is_scenario);

    assert!(
        fx2.has_aura(SPELL_COMPLETION_EFFECT),
        "deferred CompletionEffect.SpellId must execute"
    );

    let convs2 = fx2
        .session
        .quest_state()
        .quest_objective_conversation_triggers_like_cpp();
    assert_eq!(convs2.len(), 1);
    assert_eq!(convs2[0].conversation_id, 8802);

    assert!(
        fx2.has_aura(SPELL_AREA_NEW_AUTOCAST),
        "UpdateZoneAuras must run after deferred SpellId even when quest remains incomplete"
    );
}
