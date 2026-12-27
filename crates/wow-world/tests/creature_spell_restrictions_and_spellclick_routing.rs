// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.171 integration tests:
//! 1. Full `Unit::HandleSpellClick` (`Unit.cpp:11892-11975`) unit-reference routing:
//!    - Clickee-caster non-school-damage spells (`SPELL_EFFECT_APPLY_AURA`) execute live
//!      with `SMSG_SPELL_GO.caster == creature_guid` and record `CreatureAI::OnSpellClick`.
//!    - `NPC_CLICK_CAST_ORIG_CASTER_OWNER` routes another player's `owner_guid` onto the
//!      applied aura without collapsing to the clicker.
//! 2. `SpellClickInfo::IsFitToRequirements` (`ObjectMgr.cpp:184-217`, `Unit.cpp:11382-11418`):
//!    - `SPELL_CLICK_USER_PARTY` and `SPELL_CLICK_USER_RAID` evaluate live subgroup vs raid
//!      group membership against the canonical `GroupRegistry`.
//!    - `SPELL_CLICK_USER_FRIEND` on a player's own summon succeeds live.
//! 3. `CreatureAggroConfigLikeCpp` live `SpellTargetRestrictions` (`CheckTargetCreatureType`
//!    with shapeshift override & ignore aura, plus living-enemy `Targets` rejections) and
//!    `SpellCastingRequirements` (`RequiredAreasID` parent walk & `RequiresSpellFocus` aura).

use std::sync::{Arc, Mutex};

use wow_constants::{DeathState, ServerOpcodes, ShapeShiftForm};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::character_progression::{ChrRacesEntry, ChrRacesStore};
use wow_data::spell_click::{
    NpcSpellClickRowLikeCpp, NpcSpellClickStoreLikeCpp, SPELL_CLICK_USER_ANY_LIKE_CPP,
    SPELL_CLICK_USER_FRIEND_LIKE_CPP, SPELL_CLICK_USER_PARTY_LIKE_CPP,
    SPELL_CLICK_USER_RAID_LIKE_CPP, UNIT_NPC_FLAG_SPELLCLICK_LIKE_CPP,
};
use wow_data::spell_db2::{
    SpellCastTimesStore, SpellCastingRequirementsEntry, SpellCastingRequirementsStore,
    SpellCategoriesStore, SpellCooldownsStore, SpellEffectDb2Entry, SpellEffectDb2Store,
    SpellInterruptsStore, SpellMiscEntry, SpellMiscStore, SpellPowerDifficultyStore,
    SpellPowerStore, SpellShapeshiftFormEntry, SpellShapeshiftFormStore, SpellShapeshiftStore,
    SpellTargetRestrictionsEntry, SpellTargetRestrictionsStore,
};
use wow_data::{
    AreaTableEntry, AreaTableStore, ConditionEntriesByTypeStore,
    EffectiveCoreSpellDb2StoresLikeCpp, SpellStore,
};
use wow_entities::{Creature, MapObjectRecord, Player, PlayerGroupState};
use wow_map::{MapKey, MapManager};
use wow_packet::WorldPacket;
use wow_social::group::{GroupInfo, GroupMemberSlotLikeCpp, GroupRegistry, PendingInvites};
use wow_world::session::registry::build_dispatch_table;
use wow_world::session::{CreatureAggroConfigLikeCpp, WorldSession};
use wow_world_core::session::directory::PlayerRegistry;
use wow_world_core::session::{
    CreatureSpellLocationRequirementDecisionLikeCpp, CreatureSpellTargetRestrictionDecisionLikeCpp,
    SessionHubHostLikeCpp, SessionState,
};
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;
use wow_world_entities::spell_click_values::{
    NPC_CLICK_CAST_ORIG_CASTER_OWNER_LIKE_CPP, NPC_CLICK_CAST_TARGET_CLICKER_LIKE_CPP,
    RepresentedSpellClickExecutionOutcomeLikeCpp, RepresentedSpellClickUnitRefLikeCpp,
};
use wow_world_spell::{
    execute_represented_spell_click_plan_with_generator_like_cpp,
    represented_handle_spell_click_plan_like_cpp,
};

fn drain_opcodes(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(raw) = rx.try_recv() {
        if raw.len() >= 2 {
            let op = u16::from_le_bytes([raw[0], raw[1]]);
            out.push((op, raw));
        }
    }
    out
}

fn make_aura_spell_store(spell_ids: &[u32]) -> Arc<SpellStore> {
    let effects: Vec<SpellEffectDb2Entry> = spell_ids
        .iter()
        .enumerate()
        .map(|(i, &spell_id)| SpellEffectDb2Entry {
            id: (i + 1) as u32,
            difficulty_id: 0,
            effect_index: 0,
            effect: wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA,
            effect_amplitude: 0.0,
            effect_attributes: 0,
            effect_aura: wow_data::spell::aura_types::SPELL_AURA_DUMMY as i16,
            effect_aura_period: 0,
            effect_base_points: 0,
            effect_bonus_coefficient: 0.0,
            effect_chain_amplitude: 0.0,
            effect_chain_targets: 0,
            effect_die_sides: 0,
            effect_item_type: 0,
            effect_mechanic: 0,
            effect_points_per_resource: 0.0,
            effect_pos_facing: 0.0,
            effect_real_points_per_level: 0.0,
            effect_trigger_spell: 0,
            bonus_coefficient_from_ap: 0.0,
            pvp_multiplier: 0.0,
            coefficient: 0.0,
            variance: 0.0,
            resource_coefficient: 0.0,
            group_size_base_points_coefficient: 0.0,
            effect_misc_value: [0; 2],
            effect_radius_index: [0; 2],
            effect_spell_class_mask: [0; 4],
            implicit_target: [0; 2],
            spell_id,
        })
        .collect();
    let miscs: Vec<SpellMiscEntry> = spell_ids
        .iter()
        .enumerate()
        .map(|(i, &spell_id)| SpellMiscEntry {
            id: (i + 1) as u32,
            difficulty_id: 0,
            attributes: [0; 15],
            spell_id,
            ..Default::default()
        })
        .collect();
    let effective = EffectiveCoreSpellDb2StoresLikeCpp::new(
        SpellCategoriesStore::from_entries([]),
        SpellMiscStore::from_entries(miscs),
        SpellEffectDb2Store::from_entries(effects),
        SpellShapeshiftStore::from_entries([]),
        SpellInterruptsStore::from_entries([]),
        SpellCastTimesStore::from_entries([]),
        SpellCooldownsStore::from_entries([]),
        SpellCastingRequirementsStore::from_entries([]),
        SpellPowerStore::from_entries([]),
        SpellPowerDifficultyStore::from_entries([]),
    );
    let pairs: Vec<(u32, u8)> = spell_ids.iter().map(|&id| (id, 0)).collect();
    Arc::new(
        wow_world_test_support::spell_catalog::canonical_spell_store(pairs)
            .hydrate_effective_core_db2_like_cpp(effective),
    )
}

fn spawn_session_with_canonical_player(
    manager: &Arc<Mutex<MapManager>>,
    group_registry: Arc<GroupRegistry>,
    player_guid: ObjectGuid,
    map_id: u16,
    pos: Position,
) -> (WorldSession, flume::Receiver<Vec<u8>>) {
    let (_pkt_tx, pkt_rx) = flume::unbounded();
    let (send_tx, send_rx) = flume::unbounded();
    let (realm_tx, _realm_rx) = flume::unbounded();
    let mut session = WorldSession::new(
        player_guid.counter() as u32,
        format!("P{}", player_guid.counter()),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
        pkt_rx,
        send_tx,
        build_dispatch_table(),
    );
    session.set_player_registry(Arc::new(PlayerRegistry::new()));
    session.set_group_registry(group_registry, Arc::new(PendingInvites::new()));
    session.set_canonical_map_manager(Arc::clone(manager));
    session.set_condition_store(Arc::new(ConditionEntriesByTypeStore::default()));

    let mut player = Player::new(Some(player_guid.counter() as u64), false);
    player
        .unit_mut()
        .world_mut()
        .object_mut()
        .create(player_guid);
    player.unit_mut().set_level(80);
    player.unit_mut().set_max_health(5_000);
    player.unit_mut().set_health(5_000);
    player.unit_mut().set_death_state(DeathState::Alive);
    player.unit_mut().world_mut().object_mut().add_to_world();
    let handle = {
        let mut mgr = manager.lock().unwrap();
        mgr.create_world_map(u32::from(map_id), 0);
        let h = mgr
            .install_detached_player_like_cpp(Box::new(player))
            .unwrap();
        mgr.attach_player_like_cpp(h, MapKey::new(u32::from(map_id), 0), pos)
            .unwrap();
        h
    };
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.realm_id = 1;
        core.player_guid = Some(player_guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = map_id;
        core.install_realm_send_channel_for_test(realm_tx);
    }
    session.set_state(SessionState::LoggedIn);
    (session, send_rx)
}

fn spawn_spellclick_creature(
    manager: &Arc<Mutex<MapManager>>,
    map_id: u32,
    guid: ObjectGuid,
    entry: u32,
    pos: Position,
    owner_guid: Option<ObjectGuid>,
    is_summon: bool,
) {
    let mut creature = Creature::new(false);
    creature.unit_mut().world_mut().object_mut().create(guid);
    creature
        .unit_mut()
        .world_mut()
        .object_mut()
        .set_entry(entry);
    creature.unit_mut().world_mut().set_map(map_id, 0).unwrap();
    creature.unit_mut().world_mut().relocate(pos);
    creature
        .unit_mut()
        .set_npc_flags_like_cpp(UNIT_NPC_FLAG_SPELLCLICK_LIKE_CPP as u32);
    creature.ai_ownership_mut().npc_flags = UNIT_NPC_FLAG_SPELLCLICK_LIKE_CPP as u32;
    creature.unit_mut().set_level(80);
    creature.unit_mut().set_max_health(1_000);
    creature.unit_mut().set_health(1_000);
    creature.unit_mut().set_death_state(DeathState::Alive);
    if let Some(owner) = owner_guid {
        creature.unit_mut().subsystems_mut().control.owner_guid = Some(owner);
    }
    creature.set_summon_like_cpp(is_summon);
    creature.unit_mut().world_mut().object_mut().add_to_world();
    let mut mgr = manager.lock().unwrap();
    mgr.create_world_map(map_id, 0);
    mgr.find_map_mut(map_id, 0)
        .unwrap()
        .map_mut()
        .insert_map_object_record(MapObjectRecord::new_creature(creature).unwrap())
        .unwrap();
}

#[tokio::test]
async fn p2_171_spellclick_clickee_non_damage_aura_and_other_owner_original_caster_routing() {
    const MAP_ID: u16 = 571;
    const NPC_ENTRY_AURA: u32 = 91_710;
    const NPC_ENTRY_OWNER: u32 = 91_711;
    const SPELL_CLICKEE_BUFF: u32 = 71_710;
    const SPELL_OWNER_BUFF: u32 = 71_711;

    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let group_registry = Arc::new(GroupRegistry::new());
    let clicker_guid = ObjectGuid::create_player(1, 71_001);
    let other_owner_guid = ObjectGuid::create_player(1, 71_002);
    let clickee_aura_guid = ObjectGuid::create_creature_like_cpp(1, MAP_ID, NPC_ENTRY_AURA, 71_003);
    let clickee_owner_guid =
        ObjectGuid::create_creature_like_cpp(1, MAP_ID, NPC_ENTRY_OWNER, 71_004);

    let (mut session, send_rx) = spawn_session_with_canonical_player(
        &manager,
        Arc::clone(&group_registry),
        clicker_guid,
        MAP_ID,
        Position::new(10.0, 0.0, 0.0, 0.0),
    );
    // Spawn `other_owner_guid` in world on the same canonical map so C++ `ObjectAccessor`
    // resolves the distinct `OriginalCasterGUID`.
    {
        let mut other = Player::new(Some(other_owner_guid.counter() as u64), false);
        other
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(other_owner_guid);
        other.unit_mut().set_level(80);
        other.unit_mut().set_max_health(5_000);
        other.unit_mut().set_health(5_000);
        other.unit_mut().set_death_state(DeathState::Alive);
        other.unit_mut().world_mut().object_mut().add_to_world();
        let mut mgr = manager.lock().unwrap();
        let h = mgr
            .install_detached_player_like_cpp(Box::new(other))
            .unwrap();
        mgr.attach_player_like_cpp(
            h,
            MapKey::new(u32::from(MAP_ID), 0),
            Position::new(11.0, 0.0, 0.0, 0.0),
        )
        .unwrap();
    }

    spawn_spellclick_creature(
        &manager,
        u32::from(MAP_ID),
        clickee_aura_guid,
        NPC_ENTRY_AURA,
        Position::new(12.0, 0.0, 0.0, 0.0),
        None,
        false,
    );
    spawn_spellclick_creature(
        &manager,
        u32::from(MAP_ID),
        clickee_owner_guid,
        NPC_ENTRY_OWNER,
        Position::new(13.0, 0.0, 0.0, 0.0),
        Some(other_owner_guid),
        true,
    );

    session.set_spell_store(make_aura_spell_store(&[
        SPELL_CLICKEE_BUFF,
        SPELL_OWNER_BUFF,
    ]));
    session.set_npc_spell_click_store(Arc::new(NpcSpellClickStoreLikeCpp::from_rows_like_cpp(
        [
            NpcSpellClickRowLikeCpp {
                npc_entry: NPC_ENTRY_AURA,
                spell_id: SPELL_CLICKEE_BUFF,
                // caster = Clickee (bit 0 unset), target = Clicker (bit 1 set)
                cast_flags: NPC_CLICK_CAST_TARGET_CLICKER_LIKE_CPP,
                user_type: SPELL_CLICK_USER_ANY_LIKE_CPP,
            },
            NpcSpellClickRowLikeCpp {
                npc_entry: NPC_ENTRY_OWNER,
                spell_id: SPELL_OWNER_BUFF,
                // caster = Clickee, target = Clicker, origCaster = Owner (other_owner_guid)
                cast_flags: NPC_CLICK_CAST_TARGET_CLICKER_LIKE_CPP
                    | NPC_CLICK_CAST_ORIG_CASTER_OWNER_LIKE_CPP,
                user_type: SPELL_CLICK_USER_ANY_LIKE_CPP,
            },
        ],
        |entry| matches!(entry, NPC_ENTRY_AURA | NPC_ENTRY_OWNER),
        |spell| matches!(spell, SPELL_CLICKEE_BUFF | SPELL_OWNER_BUFF),
    )));

    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let spawns = CreatureSpawnCatalogsLikeCpp::empty_like_cpp();

    // 1. Clickee casts non-school-damage APPLY_AURA onto Clicker.
    let plan_buff = represented_handle_spell_click_plan_like_cpp(&session, clickee_aura_guid);
    assert_eq!(plan_buff.casts.len(), 1);
    assert_eq!(
        plan_buff.casts[0].caster,
        RepresentedSpellClickUnitRefLikeCpp::Clickee
    );
    assert_eq!(
        plan_buff.casts[0].target,
        RepresentedSpellClickUnitRefLikeCpp::Clicker
    );
    let outcome_buff = execute_represented_spell_click_plan_with_generator_like_cpp(
        &mut session,
        &item_gen,
        &spawns,
        clickee_aura_guid,
        &plan_buff,
    )
    .await;
    assert_eq!(
        outcome_buff,
        RepresentedSpellClickExecutionOutcomeLikeCpp {
            planned_casts: 1,
            executed_casts: 1,
            ai_on_spell_click_represented: true,
            ..Default::default()
        },
        "Clickee non-damage aura spell must execute cleanly rather than skipping as UnsupportedCaster"
    );
    let packets = drain_opcodes(&send_rx);
    let spell_go_raw = packets
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::SpellGo as u16)
        .expect("SMSG_SPELL_GO must be emitted for clickee aura cast");
    let mut go_pkt = WorldPacket::from_bytes(&spell_go_raw.1[2..]);
    assert_eq!(go_pkt.read_packed_guid().unwrap(), clickee_aura_guid);
    let has_buff = manager
        .lock()
        .unwrap()
        .find_map(u32::from(MAP_ID), 0)
        .unwrap()
        .map()
        .get_typed_player(clicker_guid)
        .unwrap()
        .unit()
        .subsystems()
        .auras
        .runtime_applications_like_cpp()
        .values()
        .any(|aura| aura.spell_id == SPELL_CLICKEE_BUFF as i32);
    assert!(has_buff, "Clickee buff aura must be applied to clicker");

    // 2. Clickee casts APPLY_AURA onto Clicker with ORIG_CASTER_OWNER = other_owner_guid.
    let plan_owner = represented_handle_spell_click_plan_like_cpp(&session, clickee_owner_guid);
    assert_eq!(plan_owner.casts.len(), 1);
    assert_eq!(
        plan_owner.casts[0].original_caster,
        RepresentedSpellClickUnitRefLikeCpp::Owner
    );
    let outcome_owner = execute_represented_spell_click_plan_with_generator_like_cpp(
        &mut session,
        &item_gen,
        &spawns,
        clickee_owner_guid,
        &plan_owner,
    )
    .await;
    assert_eq!(
        outcome_owner,
        RepresentedSpellClickExecutionOutcomeLikeCpp {
            planned_casts: 1,
            executed_casts: 1,
            ai_on_spell_click_represented: true,
            ..Default::default()
        },
        "ORIG_CASTER_OWNER with another player owner must execute and preserve original caster"
    );
    let owner_aura_caster = manager
        .lock()
        .unwrap()
        .find_map(u32::from(MAP_ID), 0)
        .unwrap()
        .map()
        .get_typed_player(clicker_guid)
        .unwrap()
        .unit()
        .subsystems()
        .auras
        .runtime_applications_like_cpp()
        .values()
        .find(|aura| aura.spell_id == SPELL_OWNER_BUFF as i32)
        .map(|aura| aura.caster_guid);
    assert_eq!(
        owner_aura_caster,
        Some(other_owner_guid),
        "Applied aura must carry other_owner_guid as original caster, never collapsing to clicker"
    );
}

#[test]
fn p2_171_spellclick_party_raid_and_self_summon_friend_user_type_gates() {
    const MAP_ID: u16 = 571;
    const ENTRY_PARTY: u32 = 91_720;
    const ENTRY_RAID: u32 = 91_721;
    const ENTRY_FRIEND: u32 = 91_722;
    const SPELL_PARTY: u32 = 71_720;
    const SPELL_RAID: u32 = 71_721;
    const SPELL_FRIEND: u32 = 71_722;

    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let group_registry = Arc::new(GroupRegistry::new());
    let clicker_guid = ObjectGuid::create_player(1, 71_101);
    let party_mate_guid = ObjectGuid::create_player(1, 71_102);
    let raid_mate_guid = ObjectGuid::create_player(1, 71_103);
    let outsider_guid = ObjectGuid::create_player(1, 71_104);

    // Register a raid group: clicker & party_mate in subgroup 0, raid_mate in subgroup 1.
    let mut group = GroupInfo::new(clicker_guid);
    group.group_guid = 71_777;
    group.group_flags |= 0x0002; // GROUP_FLAG_RAID
    group.members = vec![clicker_guid, party_mate_guid, raid_mate_guid];
    group.member_slots = vec![
        GroupMemberSlotLikeCpp {
            guid: clicker_guid,
            name: "Clicker".to_string(),
            race: 1,
            class: 1,
            subgroup: 0,
            flags: 0,
            roles: 0,
            ready_checked: false,
        },
        GroupMemberSlotLikeCpp {
            guid: party_mate_guid,
            name: "PartyMate".to_string(),
            race: 1,
            class: 1,
            subgroup: 0,
            flags: 0,
            roles: 0,
            ready_checked: false,
        },
        GroupMemberSlotLikeCpp {
            guid: raid_mate_guid,
            name: "RaidMate".to_string(),
            race: 1,
            class: 1,
            subgroup: 1,
            flags: 0,
            roles: 0,
            ready_checked: false,
        },
    ];
    group_registry.register_group_like_cpp(71_777, group);

    let (mut session, _send_rx) = spawn_session_with_canonical_player(
        &manager,
        Arc::clone(&group_registry),
        clicker_guid,
        MAP_ID,
        Position::new(10.0, 0.0, 0.0, 0.0),
    );
    {
        let mut mgr = manager.lock().unwrap();
        let player = mgr
            .find_map_mut(u32::from(MAP_ID), 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(clicker_guid)
            .unwrap();
        player.gameplay_state_mut().group = Some(PlayerGroupState {
            group_guid: ObjectGuid::new(((HighGuid::Party as i64) << 58) | (1_i64 << 42), 71_777),
            leader_guid: clicker_guid,
            role_mask: 0,
            subgroup: 0,
        });
    }
    session.set_npc_spell_click_store(Arc::new(NpcSpellClickStoreLikeCpp::from_rows_like_cpp(
        [
            NpcSpellClickRowLikeCpp {
                npc_entry: ENTRY_PARTY,
                spell_id: SPELL_PARTY,
                cast_flags: 0,
                user_type: SPELL_CLICK_USER_PARTY_LIKE_CPP,
            },
            NpcSpellClickRowLikeCpp {
                npc_entry: ENTRY_RAID,
                spell_id: SPELL_RAID,
                cast_flags: 0,
                user_type: SPELL_CLICK_USER_RAID_LIKE_CPP,
            },
            NpcSpellClickRowLikeCpp {
                npc_entry: ENTRY_FRIEND,
                spell_id: SPELL_FRIEND,
                cast_flags: 0,
                user_type: SPELL_CLICK_USER_FRIEND_LIKE_CPP,
            },
        ],
        |entry| matches!(entry, ENTRY_PARTY | ENTRY_RAID | ENTRY_FRIEND),
        |spell| matches!(spell, SPELL_PARTY | SPELL_RAID | SPELL_FRIEND),
    )));

    let raid_mate_party_npc = ObjectGuid::create_creature_like_cpp(1, MAP_ID, ENTRY_PARTY, 71_201);
    let raid_mate_raid_npc = ObjectGuid::create_creature_like_cpp(1, MAP_ID, ENTRY_RAID, 71_202);
    let party_mate_party_npc = ObjectGuid::create_creature_like_cpp(1, MAP_ID, ENTRY_PARTY, 71_203);
    let outsider_raid_npc = ObjectGuid::create_creature_like_cpp(1, MAP_ID, ENTRY_RAID, 71_204);
    let own_summon_friend_npc =
        ObjectGuid::create_creature_like_cpp(1, MAP_ID, ENTRY_FRIEND, 71_205);

    spawn_spellclick_creature(
        &manager,
        u32::from(MAP_ID),
        raid_mate_party_npc,
        ENTRY_PARTY,
        Position::new(12.0, 0.0, 0.0, 0.0),
        Some(raid_mate_guid),
        true,
    );
    spawn_spellclick_creature(
        &manager,
        u32::from(MAP_ID),
        raid_mate_raid_npc,
        ENTRY_RAID,
        Position::new(12.0, 0.0, 0.0, 0.0),
        Some(raid_mate_guid),
        true,
    );
    spawn_spellclick_creature(
        &manager,
        u32::from(MAP_ID),
        party_mate_party_npc,
        ENTRY_PARTY,
        Position::new(12.0, 0.0, 0.0, 0.0),
        Some(party_mate_guid),
        true,
    );
    spawn_spellclick_creature(
        &manager,
        u32::from(MAP_ID),
        outsider_raid_npc,
        ENTRY_RAID,
        Position::new(12.0, 0.0, 0.0, 0.0),
        Some(outsider_guid),
        true,
    );
    spawn_spellclick_creature(
        &manager,
        u32::from(MAP_ID),
        own_summon_friend_npc,
        ENTRY_FRIEND,
        Position::new(12.0, 0.0, 0.0, 0.0),
        Some(clicker_guid),
        true,
    );

    // Raid-mate in different subgroup: RAID allowed, PARTY rejected.
    let plan_rm_party = represented_handle_spell_click_plan_like_cpp(&session, raid_mate_party_npc);
    assert!(!plan_rm_party.exact_context_unrepresented);
    assert!(plan_rm_party.casts.is_empty());

    let plan_rm_raid = represented_handle_spell_click_plan_like_cpp(&session, raid_mate_raid_npc);
    assert!(!plan_rm_raid.exact_context_unrepresented);
    assert_eq!(plan_rm_raid.casts.len(), 1);
    assert_eq!(plan_rm_raid.casts[0].spell_id, SPELL_RAID);

    // Party-mate in same subgroup: PARTY allowed.
    let plan_pm_party =
        represented_handle_spell_click_plan_like_cpp(&session, party_mate_party_npc);
    assert!(!plan_pm_party.exact_context_unrepresented);
    assert_eq!(plan_pm_party.casts.len(), 1);
    assert_eq!(plan_pm_party.casts[0].spell_id, SPELL_PARTY);

    // Outsider: RAID rejected cleanly.
    let plan_out_raid = represented_handle_spell_click_plan_like_cpp(&session, outsider_raid_npc);
    assert!(!plan_out_raid.exact_context_unrepresented);
    assert!(plan_out_raid.casts.is_empty());

    // Own summon: FRIEND succeeds live.
    let plan_own_friend =
        represented_handle_spell_click_plan_like_cpp(&session, own_summon_friend_npc);
    assert!(!plan_own_friend.exact_context_unrepresented);
    assert_eq!(plan_own_friend.casts.len(), 1);
    assert_eq!(plan_own_friend.casts[0].spell_id, SPELL_FRIEND);
}

#[test]
fn p2_171_creature_aggro_config_target_and_location_contract_matrix() {
    const SPELL_BEAST: u32 = 71_730;
    const SPELL_AREA_AND_FOCUS: u32 = 71_731;

    let config = CreatureAggroConfigLikeCpp {
        spell_target_restrictions_store: Some(Arc::new(
            SpellTargetRestrictionsStore::from_entries([SpellTargetRestrictionsEntry {
                id: 1,
                difficulty_id: 0,
                cone_degrees: 0.0,
                max_targets: 0,
                max_target_level: 0,
                target_creature_type: 1 << 0, // Beast
                targets: 0x0000_0002,
                width: 0.0,
                spell_id: SPELL_BEAST,
            }]),
        )),
        spell_casting_requirements_store: Some(Arc::new(
            SpellCastingRequirementsStore::from_entries([SpellCastingRequirementsEntry {
                id: 1,
                spell_id: SPELL_AREA_AND_FOCUS as i32,
                facing_caster_flags: 0,
                min_faction_id: 0,
                min_reputation: 0,
                required_areas_id: 70,
                required_aura_vision: 0,
                requires_spell_focus: 205,
            }]),
        )),
        chr_races_store: Some(Arc::new(ChrRacesStore::from_entries([ChrRacesEntry {
            id: 1,
            client_prefix: "Hu".to_string(),
            client_file_string: "Human".to_string(),
            name: "Human".to_string(),
            flags: 0,
            male_display_id: 49,
            female_display_id: 50,
            high_res_male_display_id: 0,
            high_res_female_display_id: 0,
            res_sickness_spell_id: 15007,
            splash_sound_id: 0,
            create_screen_file_data_id: 0,
            select_screen_file_data_id: 0,
            low_res_screen_file_data_id: 0,
            altered_form_start_visual_kit_id: [0; 3],
            altered_form_finish_visual_kit_id: [0; 3],
            heritage_armor_achievement_id: 0,
            starting_level: 1,
            ui_display_order: 0,
            playable_race_bit: 0,
            female_skeleton_file_data_id: 0,
            male_skeleton_file_data_id: 0,
            helmet_anim_scaling_race_id: 0,
            transmogrify_disabled_slot_mask: 0,
            faction_id: 1,
            cinematic_sequence_id: 0,
            base_language: 7,
            creature_type: 7, // Humanoid
            alliance: 0,
            race_related: 0,
            unaltered_visual_race_id: 0,
            default_class_id: 1,
            neutral_race_id: 0,
        }]))),
        spell_shapeshift_form_store: Some(Arc::new(SpellShapeshiftFormStore::from_entries([
            SpellShapeshiftFormEntry {
                id: ShapeShiftForm::CatForm as u8 as u32,
                name: "Cat Form".to_string(),
                creature_type: 1, // Beast
                flags: 0,
                attack_icon_file_id: 0,
                bonus_action_bar: 0,
                combat_round_time: 1000,
                damage_variance: 0.0,
                mount_type_id: 0,
                creature_display_id: [0; 4],
                preset_spell_id: [0; 8],
            },
        ]))),
        area_table_store: Some(Arc::new(
            AreaTableStore::from_entries([
                AreaTableEntry {
                    id: 100,
                    continent_id: 0,
                    parent_area_id: 0,
                    area_bit: 1,
                    exploration_level: 1,
                    mount_flags: 0,
                    flags: 0,
                },
                AreaTableEntry {
                    id: 101,
                    continent_id: 0,
                    parent_area_id: 100,
                    area_bit: 2,
                    exploration_level: 1,
                    mount_flags: 0,
                    flags: 0,
                },
                AreaTableEntry {
                    id: 200,
                    continent_id: 0,
                    parent_area_id: 0,
                    area_bit: 3,
                    exploration_level: 1,
                    mount_flags: 0,
                    flags: 0,
                },
            ])
            .with_area_group_members_like_cpp([(70, 100)]),
        )),
        ..Default::default()
    };

    assert_eq!(
        config.evaluate_creature_target_restrictions_like_cpp(SPELL_BEAST, 0, 1, 0, false),
        CreatureSpellTargetRestrictionDecisionLikeCpp::Rejected
    );
    assert_eq!(
        config.evaluate_creature_target_restrictions_like_cpp(
            SPELL_BEAST,
            0,
            1,
            ShapeShiftForm::CatForm as u8,
            false
        ),
        CreatureSpellTargetRestrictionDecisionLikeCpp::Allowed
    );
    assert_eq!(
        config.evaluate_creature_target_restrictions_like_cpp(SPELL_BEAST, 0, 1, 0, true),
        CreatureSpellTargetRestrictionDecisionLikeCpp::Allowed
    );

    assert_eq!(
        config.evaluate_creature_casting_requirements_like_cpp(SPELL_AREA_AND_FOCUS, 200, |_| true),
        CreatureSpellLocationRequirementDecisionLikeCpp::Rejected
    );
    assert_eq!(
        config.evaluate_creature_casting_requirements_like_cpp(SPELL_AREA_AND_FOCUS, 101, |_| {
            false
        }),
        CreatureSpellLocationRequirementDecisionLikeCpp::Rejected
    );
    assert_eq!(
        config.evaluate_creature_casting_requirements_like_cpp(SPELL_AREA_AND_FOCUS, 101, |f| {
            f == 205
        }),
        CreatureSpellLocationRequirementDecisionLikeCpp::Allowed
    );
}
