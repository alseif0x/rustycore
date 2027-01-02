// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.189 integration tests:
//! - Auto-repeat ranged combat (`CURRENT_AUTOREPEAT_SPELL`): Hunter `Auto Shot` (`75`) pause/resume
//!   vs Wand `Shoot` (`5019`) cancel + `SMSG_CANCEL_AUTO_REPEAT` (`0x26DE`) and `CMSG_CANCEL_AUTO_REPEAT_SPELL`.
//! - On-next-swing melee spells (`CURRENT_MELEE_SPELL`): `Heroic Strike`/`Cleave` arm, replace,
//!   `CMSG_CANCEL_CAST`, white-swing suppression on ready `BASE_ATTACK`, and deferred execution.
//! - Ranged weapon/AP scaling (`Spell::EffectWeaponDmg`), C++ 3.4.3 `Unit::GetAPMultiplier`
//!   normalized speeds (Dagger `1.7s`, 1H `2.4s`, 2H `3.3s`, Thrown `2.0s`, Bow actual delay),
//!   `GetRangedModRange()` (`ItemSparse.ItemRange`), and `Spell::CheckItems` ranged/Thrown validation.

use std::sync::Arc;
use std::time::Instant;

use wow_constants::{
    ClientOpcodes, DeathState, MovementFlag, ServerOpcodes, SpellCastResult, WeaponAttackType,
};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::spell::{attributes, spell_effect_types};
use wow_data::{
    EffectiveCoreSpellDb2StoresLikeCpp, ItemRecord, ItemStatsStore, ItemStore,
    ItemWeaponTemplateEntry, SpellCastTimesStore, SpellCastingRequirementsStore,
    SpellCategoriesEntry, SpellCategoriesStore, SpellCooldownsStore, SpellEffectDb2Entry,
    SpellEffectDb2Store, SpellEffectInfo, SpellInfo, SpellInterruptsStore, SpellMiscEntry,
    SpellMiscStore, SpellPowerDifficultyStore, SpellPowerStore, SpellRangeEntry, SpellRangeStore,
    SpellShapeshiftStore, SpellStore,
};
use wow_entities::{
    Creature, CurrentSpellSlot, EQUIPMENT_SLOT_MAINHAND, EQUIPMENT_SLOT_RANGED, Item,
    MapObjectRecord, Player, PlayerEffectiveCombatStatsLikeCpp, PlayerInventoryItem,
    SpellCastMetadata, SpellCastState,
};
use wow_map::MapKey;
use wow_packet::WorldPacket;
use wow_packet::packets::spell::{SpellCastVisual, SpellTargetData};
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{
    SessionHandlerCatalogsLikeCpp, SessionState, SharedCanonicalMapManager, WorldSession,
};
use wow_world_core::session::SessionHubHostLikeCpp;
use wow_world_creature::{
    RepresentedArmorMitigationLikeCpp, RepresentedMeleeDamageBonusLikeCpp,
    take_canonical_player_attack_swings_like_cpp,
};
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;
use wow_world_spell::melee_rules::{
    RepresentedMeleeAttackerFactsLikeCpp, RepresentedMeleeDamageTakenLikeCpp,
    RepresentedMeleeVictimFactsLikeCpp,
};
use wow_world_spell::{
    HUNTER_AUTO_SHOT_SPELL_ID_LIKE_CPP, WAND_SHOOT_SPELL_ID_LIKE_CPP,
    check_client_cast_prerequisites_like_cpp, check_ranged_weapon_and_ammo_like_cpp,
    execute_ready_on_next_swing_melee_spell_like_cpp,
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp,
    teardown_player_spells_on_death_or_transfer_like_cpp,
    tick_auto_repeat_spell_with_diff_like_cpp,
};
use wow_world_test_support::map_objects::shared_map_manager;

const SPELL_HEROIC_STRIKE: i32 = 78;
const SPELL_CLEAVE: i32 = 845;
const SPELL_AIMED_SHOT: i32 = 19_434;
const SPELL_SINISTER_STRIKE: i32 = 1_752;
const SPELL_THROWN_SHOT: i32 = 2_764;

const ITEM_BOW: u32 = 50_101;
const ITEM_WAND: u32 = 50_102;
const ITEM_THROWN: u32 = 50_103;
const ITEM_DAGGER: u32 = 50_104;
const ITEM_SWORD_1H: u32 = 50_105;
const ITEM_AXE_2H: u32 = 50_106;

fn spawn_player(
    canonical: &SharedCanonicalMapManager,
    guid: ObjectGuid,
    pos: Position,
) -> wow_map::PlayerHandle {
    let mut player = Player::new(Some(1), false);
    {
        let u = player.unit_mut();
        u.world_mut().object_mut().create(guid);
        u.world_mut().set_map(0, 0).unwrap();
        u.world_mut().relocate(pos);
        u.set_level(80);
        u.set_max_health(5_000);
        u.set_health(5_000);
        u.set_death_state(DeathState::Alive);
        u.set_faction(1);
        u.set_base_attack_time_like_cpp(WeaponAttackType::BaseAttack, 2_000);
        u.set_base_attack_time_like_cpp(WeaponAttackType::RangedAttack, 2_000);
        u.set_attack_timer(WeaponAttackType::BaseAttack, 0);
        u.set_attack_timer(WeaponAttackType::RangedAttack, 0);
        u.world_mut().object_mut().add_to_world();
    }
    let mut guard = canonical.lock().unwrap();
    let handle = guard
        .install_detached_player_like_cpp(Box::new(player))
        .unwrap();
    guard
        .attach_player_like_cpp(handle, MapKey::new(0, 0), pos)
        .unwrap();
    handle
}

fn spawn_creature(
    canonical: &SharedCanonicalMapManager,
    guid: ObjectGuid,
    entry: u32,
    pos: Position,
    hp: u64,
) {
    let mut creature = Creature::new(false);
    {
        let u = creature.unit_mut();
        u.world_mut().object_mut().create(guid);
        u.world_mut().object_mut().set_entry(entry);
        u.world_mut().set_map(0, 0).unwrap();
        u.world_mut().relocate(pos);
        u.set_level(80);
        u.set_max_health(hp);
        u.set_health(hp);
        u.set_death_state(DeathState::Alive);
        u.set_faction(14);
        u.world_mut().object_mut().add_to_world();
    }
    let mut guard = canonical.lock().unwrap();
    guard
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .insert_map_object_record(MapObjectRecord::new_creature(creature).unwrap())
        .unwrap();
}

#[allow(clippy::too_many_arguments)]
fn equip_item(
    canonical: &SharedCanonicalMapManager,
    player_guid: ObjectGuid,
    slot: u8,
    item_guid: ObjectGuid,
    entry_id: u32,
    stack_count: u32,
    durability: u32,
    max_durability: u32,
) {
    let mut guard = canonical.lock().unwrap();
    let player = guard
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .get_typed_player_mut(player_guid)
        .unwrap();
    let mut item = Item::new(0);
    item.object_mut().create(item_guid);
    item.object_mut().set_entry(entry_id);
    item.set_owner_guid(player_guid);
    item.set_count(stack_count);
    item.set_max_durability(max_durability);
    item.set_durability(durability);
    let inv = player.inventory_runtime_mut_like_cpp();
    inv.item_objects_mut().insert(item_guid, item);
    inv.inventory_items_mut().insert(
        slot,
        PlayerInventoryItem {
            guid: item_guid,
            entry_id,
            db_guid: item_guid.counter() as u64,
            inventory_type: None,
        },
    );
}

fn clear_equip_slot(canonical: &SharedCanonicalMapManager, player_guid: ObjectGuid, slot: u8) {
    let mut guard = canonical.lock().unwrap();
    let player = guard
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .get_typed_player_mut(player_guid)
        .unwrap();
    let inv = player.inventory_runtime_mut_like_cpp();
    if let Some(removed) = inv.inventory_items_mut().remove(&slot) {
        inv.item_objects_mut().remove(&removed.guid);
    }
}

fn setup_session(
    player_guid: ObjectGuid,
    pos: Position,
) -> (
    WorldSession,
    flume::Receiver<Vec<u8>>,
    SharedCanonicalMapManager,
) {
    let canonical = shared_map_manager();
    canonical
        .lock()
        .unwrap()
        .create_map_entry(0, 0, 0, wow_map::ManagedMapKind::World);
    let handle = spawn_player(&canonical, player_guid, pos);
    let (send_tx, send_rx) = flume::bounded(256);
    let (_pkt_tx, pkt_rx) = flume::bounded(8);
    let mut session = WorldSession::new(
        1,
        "Hunter".to_string(),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".to_string(),
        pkt_rx,
        send_tx,
        build_dispatch_table(),
    );
    session.set_canonical_map_manager(Arc::clone(&canonical));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(player_guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = 0;
    }
    session.set_state(SessionState::LoggedIn);
    (session, send_rx, canonical)
}

fn spell_info(spell_id: i32, effect: u32, bp: i32) -> SpellInfo {
    SpellInfo {
        spell_id,
        cast_time_ms: 0,
        cooldown_ms: 0,
        recovery_time_ms: 0,
        effect_type: effect,
        effect_base_points: bp,
        effect_bonus_coefficient: 0.0,
        aura_type: None,
        display_flags: 0,
        requires_spell_focus: 0,
        power_costs: Vec::new(),
        effects: vec![SpellEffectInfo {
            effect_index: 0,
            effect,
            effect_aura: 0,
            effect_base_points: bp,
            effect_mechanic: 0,
            effect_amplitude: 0.0,
            effect_die_sides: 0,
            effect_bonus_coefficient_from_ap: 0.0,
            effect_spell_class_mask: [0; 4],
            effect_misc_value_1: 0,
            effect_misc_value_2: 0,
            effect_trigger_spell: 0,
            effect_radius_index_1: 0,
            position_facing: 0.0,
            chain_targets: 0,
            implicit_target_1: 0,
            implicit_target_2: 0,
            polarity_metadata: None,
        }],
    }
}

fn db2_effect(id: u32, spell_id: u32, effect: u32, bp: i32) -> SpellEffectDb2Entry {
    SpellEffectDb2Entry {
        id,
        spell_id,
        difficulty_id: 0,
        effect_index: 0,
        effect,
        effect_aura: 0,
        effect_amplitude: 0.0,
        effect_attributes: 0,
        effect_aura_period: 0,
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
        effect_base_points: bp,
        effect_die_sides: 0,
        effect_misc_value: [0; 2],
        effect_radius_index: [0; 2],
        effect_spell_class_mask: [0; 4],
        implicit_target: [6, 0],
    }
}

fn spell_cat(id: u32, spell_id: u32, defense_type: i8) -> SpellCategoriesEntry {
    SpellCategoriesEntry {
        id,
        difficulty_id: 0,
        category: 0,
        defense_type,
        dispel_type: 0,
        mechanic: 0,
        prevention_type: 0,
        start_recovery_category: 0,
        charge_category: 0,
        spell_id,
    }
}

fn item_record(id: u32, class_id: u8, subclass_id: u8, inventory_type: i8) -> ItemRecord {
    ItemRecord {
        id,
        class_id,
        subclass_id,
        material: 1,
        inventory_type,
        sheathe_type: 0,
        random_select: 0,
        random_suffix_group_id: 0,
        scaling_stat_distribution_id: 0,
        scaling_stat_value: 0,
    }
}

fn weapon_tpl(delay_ms: u16) -> ItemWeaponTemplateEntry {
    ItemWeaponTemplateEntry {
        dmg_variance: 0.0,
        item_delay: delay_ms,
        min_damage: [100, 0, 0, 0, 0],
        max_damage: [100, 0, 0, 0, 0],
        damage_damage_type: 0,
    }
}

fn install_p2_189_catalogs(session: &mut WorldSession) {
    let mut base = SpellStore::new();
    for (id, eff, bp) in [
        (
            HUNTER_AUTO_SHOT_SPELL_ID_LIKE_CPP,
            spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
            100,
        ),
        (
            WAND_SHOOT_SPELL_ID_LIKE_CPP,
            spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
            75,
        ),
        (
            SPELL_HEROIC_STRIKE,
            spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
            250,
        ),
        (
            SPELL_CLEAVE,
            spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
            180,
        ),
        (
            SPELL_AIMED_SHOT,
            spell_effect_types::SPELL_EFFECT_NORMALIZED_WEAPON_DMG,
            50,
        ),
        (
            SPELL_SINISTER_STRIKE,
            spell_effect_types::SPELL_EFFECT_NORMALIZED_WEAPON_DMG,
            0,
        ),
        (
            SPELL_THROWN_SHOT,
            spell_effect_types::SPELL_EFFECT_NORMALIZED_WEAPON_DMG,
            0,
        ),
    ] {
        base.insert(id, spell_info(id, eff, bp));
    }
    let mut auto_attrs = [0_i32; 15];
    auto_attrs[0] = attributes::SPELL_ATTR0_USES_RANGED_SLOT as i32;
    auto_attrs[2] = attributes::SPELL_ATTR2_AUTO_REPEAT as i32;
    auto_attrs[7] = attributes::SPELL_ATTR7_NO_ATTACK_MISS as i32;
    let mut swing_attrs = [0_i32; 15];
    swing_attrs[0] = attributes::SPELL_ATTR0_ON_NEXT_SWING as i32;
    swing_attrs[7] = attributes::SPELL_ATTR7_NO_ATTACK_MISS as i32;
    let mut ranged_attrs = [0_i32; 15];
    ranged_attrs[0] = attributes::SPELL_ATTR0_USES_RANGED_SLOT as i32;
    ranged_attrs[7] = attributes::SPELL_ATTR7_NO_ATTACK_MISS as i32;
    let mut no_miss_attrs = [0_i32; 15];
    no_miss_attrs[7] = attributes::SPELL_ATTR7_NO_ATTACK_MISS as i32;

    let spell_store = Arc::new(base.hydrate_effective_core_db2_like_cpp(
        EffectiveCoreSpellDb2StoresLikeCpp::new(
            SpellCategoriesStore::from_entries([
                spell_cat(1, SPELL_AIMED_SHOT as u32, 3),
                spell_cat(2, SPELL_THROWN_SHOT as u32, 3),
            ]),
            SpellMiscStore::from_entries([
                SpellMiscEntry {
                    id: 1,
                    spell_id: HUNTER_AUTO_SHOT_SPELL_ID_LIKE_CPP as u32,
                    attributes: auto_attrs,
                    range_index: 1,
                    school_mask: 1,
                    ..Default::default()
                },
                SpellMiscEntry {
                    id: 2,
                    spell_id: WAND_SHOOT_SPELL_ID_LIKE_CPP as u32,
                    attributes: auto_attrs,
                    range_index: 1,
                    school_mask: 4,
                    ..Default::default()
                },
                SpellMiscEntry {
                    id: 3,
                    spell_id: SPELL_HEROIC_STRIKE as u32,
                    attributes: swing_attrs,
                    school_mask: 1,
                    ..Default::default()
                },
                SpellMiscEntry {
                    id: 4,
                    spell_id: SPELL_CLEAVE as u32,
                    attributes: swing_attrs,
                    school_mask: 1,
                    ..Default::default()
                },
                SpellMiscEntry {
                    id: 5,
                    spell_id: SPELL_AIMED_SHOT as u32,
                    attributes: ranged_attrs,
                    range_index: 1,
                    school_mask: 1,
                    ..Default::default()
                },
                SpellMiscEntry {
                    id: 6,
                    spell_id: SPELL_SINISTER_STRIKE as u32,
                    attributes: no_miss_attrs,
                    school_mask: 1,
                    ..Default::default()
                },
                SpellMiscEntry {
                    id: 7,
                    spell_id: SPELL_THROWN_SHOT as u32,
                    attributes: ranged_attrs,
                    range_index: 1,
                    school_mask: 1,
                    ..Default::default()
                },
            ]),
            SpellEffectDb2Store::from_entries([
                db2_effect(
                    1,
                    HUNTER_AUTO_SHOT_SPELL_ID_LIKE_CPP as u32,
                    spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
                    100,
                ),
                db2_effect(
                    2,
                    WAND_SHOOT_SPELL_ID_LIKE_CPP as u32,
                    spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
                    75,
                ),
                db2_effect(
                    3,
                    SPELL_HEROIC_STRIKE as u32,
                    spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
                    250,
                ),
                db2_effect(
                    4,
                    SPELL_CLEAVE as u32,
                    spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
                    180,
                ),
                db2_effect(
                    5,
                    SPELL_AIMED_SHOT as u32,
                    spell_effect_types::SPELL_EFFECT_NORMALIZED_WEAPON_DMG,
                    50,
                ),
                db2_effect(
                    6,
                    SPELL_SINISTER_STRIKE as u32,
                    spell_effect_types::SPELL_EFFECT_NORMALIZED_WEAPON_DMG,
                    0,
                ),
                db2_effect(
                    7,
                    SPELL_THROWN_SHOT as u32,
                    spell_effect_types::SPELL_EFFECT_NORMALIZED_WEAPON_DMG,
                    0,
                ),
            ]),
            SpellShapeshiftStore::from_entries([]),
            SpellInterruptsStore::from_entries([]),
            SpellCastTimesStore::from_entries([]),
            SpellCooldownsStore::from_entries([]),
            SpellCastingRequirementsStore::from_entries([]),
            SpellPowerStore::from_entries([]),
            SpellPowerDifficultyStore::from_entries([]),
        ),
    ));

    let range_store = Arc::new(SpellRangeStore::from_entries([SpellRangeEntry {
        id: 1,
        display_name: "Ranged30".to_string(),
        display_name_short: "30y".to_string(),
        flags: 0,
        range_min: [0.0, 0.0],
        range_max: [30.0, 30.0],
    }]));
    let item_store = Arc::new(ItemStore::from_records([
        item_record(ITEM_BOW, 2, 2, 15),
        item_record(ITEM_WAND, 2, 19, 26),
        item_record(ITEM_THROWN, 2, 16, 25),
        item_record(ITEM_DAGGER, 2, 15, 13),
        item_record(ITEM_SWORD_1H, 2, 7, 13),
        item_record(ITEM_AXE_2H, 2, 1, 17),
    ]));
    let stats_store = Arc::new(
        ItemStatsStore::from_weapon_templates([
            (ITEM_BOW, weapon_tpl(3_000)),
            (ITEM_WAND, weapon_tpl(1_800)),
            (ITEM_THROWN, weapon_tpl(1_400)),
            (ITEM_DAGGER, weapon_tpl(1_800)),
            (ITEM_SWORD_1H, weapon_tpl(2_600)),
            (ITEM_AXE_2H, weapon_tpl(3_600)),
        ])
        .with_ranged_mod_ranges_like_cpp([(ITEM_BOW, 120.0), (ITEM_WAND, 100.0)]),
    );

    let cat = wow_world_quest::QuestItemStorageHostLikeCpp::catalogs_mut(session);
    cat.spell_catalogs.spell_store = Some(spell_store);
    cat.spell_catalogs.spell_range_store = Some(range_store);
    cat.items.store = Some(item_store);
    cat.items.stats_store = Some(stats_store);
}

fn creature_hp(canonical: &SharedCanonicalMapManager, guid: ObjectGuid) -> u64 {
    canonical
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_creature(guid)
        .unwrap()
        .current_health()
}

fn drain_cancel_auto_repeat_guids(rx: &flume::Receiver<Vec<u8>>) -> Vec<ObjectGuid> {
    let mut out = Vec::new();
    while let Ok(bytes) = rx.try_recv() {
        let mut pkt = WorldPacket::from_bytes(&bytes);
        if pkt.read_uint16().ok() == Some(ServerOpcodes::CancelAutoRepeat as u16)
            && let Ok(guid) = pkt.read_packed_guid()
        {
            out.push(guid);
        }
    }
    out
}

fn drain_opcodes(rx: &flume::Receiver<Vec<u8>>) -> Vec<u16> {
    let mut out = Vec::new();
    while let Ok(bytes) = rx.try_recv() {
        let mut pkt = WorldPacket::from_bytes(&bytes);
        if let Ok(op) = pkt.read_uint16() {
            out.push(op);
        }
    }
    out
}

async fn dispatch_client_opcode(
    session: &mut WorldSession,
    opcode: ClientOpcodes,
    packet: WorldPacket,
) {
    let catalogs = SessionHandlerCatalogsLikeCpp::default();
    let entry = registered_handler_entries_like_cpp()
        .find(|e| e.opcode == opcode)
        .expect("registered handler");
    (entry.handler)(session, &catalogs, packet).await;
}

async fn cast_spell(
    session: &mut WorldSession,
    guid_gen: &ObjectGuidGenerator,
    catalogs: &CreatureSpawnCatalogsLikeCpp,
    spell_id: i32,
    target_guid: ObjectGuid,
    cast_id: ObjectGuid,
) {
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        session,
        guid_gen,
        catalogs,
        spell_id,
        target_guid,
        cast_id,
        SpellCastVisual::default(),
        SpellTargetData::default(),
        SpellCastMetadata::default(),
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn hunter_auto_shot_pauses_on_move_cast_range_and_resumes_like_cpp() {
    let caster_guid = ObjectGuid::create_player(1, 89_101);
    let target_guid = ObjectGuid::create_creature_like_cpp(1, 0, 3_000, 89_201);
    let (mut session, send_rx, canonical) =
        setup_session(caster_guid, Position::new(0.0, 0.0, 0.0, 0.0));
    install_p2_189_catalogs(&mut session);
    equip_item(
        &canonical,
        caster_guid,
        EQUIPMENT_SLOT_RANGED,
        ObjectGuid::create_item(1, 89_301),
        ITEM_BOW,
        1,
        50,
        50,
    );
    // 34y > 30y base range, but <= 36y (`30.0 * 120.0 * 0.01`) via GetRangedModRange().
    spawn_creature(
        &canonical,
        target_guid,
        3_000,
        Position::new(34.0, 0.0, 0.0, 0.0),
        1_000,
    );

    let guid_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let catalogs = CreatureSpawnCatalogsLikeCpp::default();
    let cast_id = ObjectGuid::new(0, 1);

    // 1. Casting Auto Shot arms CURRENT_AUTOREPEAT_SPELL and fires shot #1 immediately.
    cast_spell(
        &mut session,
        &guid_gen,
        &catalogs,
        HUNTER_AUTO_SHOT_SPELL_ID_LIKE_CPP,
        target_guid,
        cast_id,
    )
    .await;
    assert_eq!(creature_hp(&canonical, target_guid), 900);
    assert!(drain_cancel_auto_repeat_guids(&send_rx).is_empty());
    {
        let guard = canonical.lock().unwrap();
        let p = guard
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(caster_guid)
            .unwrap();
        assert!(
            p.unit()
                .subsystems()
                .spells
                .current_spell(CurrentSpellSlot::Autorepeat)
                .is_some()
        );
        assert_eq!(p.unit().attack_timer(WeaponAttackType::RangedAttack), 2_000);
    }

    // 2. Moving pauses Auto Shot (no shot fired, stays armed, zero CancelAutoRepeat).
    {
        let mut guard = canonical.lock().unwrap();
        guard
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(caster_guid)
            .unwrap()
            .unit_mut()
            .set_movement_flags_like_cpp(MovementFlag::FORWARD);
    }
    tick_auto_repeat_spell_with_diff_like_cpp(&mut session, 2_500, &guid_gen, &catalogs).await;
    assert_eq!(creature_hp(&canonical, target_guid), 900);
    assert!(drain_cancel_auto_repeat_guids(&send_rx).is_empty());

    // 3. Stopping movement resumes immediately and fires shot #2.
    {
        let mut guard = canonical.lock().unwrap();
        guard
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(caster_guid)
            .unwrap()
            .unit_mut()
            .set_movement_flags_like_cpp(MovementFlag::empty());
    }
    tick_auto_repeat_spell_with_diff_like_cpp(&mut session, 100, &guid_gen, &catalogs).await;
    assert_eq!(creature_hp(&canonical, target_guid), 800);

    // 4. Active non-melee cast pauses Auto Shot without cancelling.
    {
        let mut guard = canonical.lock().unwrap();
        guard
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(caster_guid)
            .unwrap()
            .unit_mut()
            .subsystems_mut()
            .spells
            .execution
            .active = Some(SpellCastState {
            spell_id: SPELL_AIMED_SHOT,
            target_guid,
            target_data: Default::default(),
            cast_id,
            cast_start_time: Instant::now(),
            cast_time_ms: 2_000,
            spell_visual: Default::default(),
            metadata: SpellCastMetadata::default(),
        });
    }
    tick_auto_repeat_spell_with_diff_like_cpp(&mut session, 2_500, &guid_gen, &catalogs).await;
    assert_eq!(creature_hp(&canonical, target_guid), 800);
    assert!(drain_cancel_auto_repeat_guids(&send_rx).is_empty());

    // Out of range -> CastFailed WITHOUT CancelAutoRepeat; back in range -> shot #3.
    {
        let mut guard = canonical.lock().unwrap();
        let map = guard.find_map_mut(0, 0).unwrap().map_mut();
        map.get_typed_player_mut(caster_guid)
            .unwrap()
            .unit_mut()
            .subsystems_mut()
            .spells
            .execution
            .active = None;
        map.get_typed_creature_mut(target_guid)
            .unwrap()
            .unit_mut()
            .world_mut()
            .relocate(Position::new(45.0, 0.0, 0.0, 0.0));
    }
    let _ = drain_opcodes(&send_rx);
    tick_auto_repeat_spell_with_diff_like_cpp(&mut session, 100, &guid_gen, &catalogs).await;
    assert_eq!(creature_hp(&canonical, target_guid), 800);
    let ops = drain_opcodes(&send_rx);
    assert!(ops.contains(&(ServerOpcodes::CastFailed as u16)));
    assert!(!ops.contains(&(ServerOpcodes::CancelAutoRepeat as u16)));

    {
        let mut guard = canonical.lock().unwrap();
        guard
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_creature_mut(target_guid)
            .unwrap()
            .unit_mut()
            .world_mut()
            .relocate(Position::new(34.0, 0.0, 0.0, 0.0));
    }
    tick_auto_repeat_spell_with_diff_like_cpp(&mut session, 100, &guid_gen, &catalogs).await;
    assert_eq!(creature_hp(&canonical, target_guid), 700);

    // 5. CMSG_CANCEL_AUTO_REPEAT_SPELL cancels Auto Shot and emits SMSG_CANCEL_AUTO_REPEAT (0x26DE).
    let _ = drain_opcodes(&send_rx);
    dispatch_client_opcode(
        &mut session,
        ClientOpcodes::CancelAutoRepeatSpell,
        WorldPacket::new_empty(),
    )
    .await;
    assert_eq!(drain_cancel_auto_repeat_guids(&send_rx), vec![caster_guid]);
    let guard = canonical.lock().unwrap();
    let p = guard
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_player(caster_guid)
        .unwrap();
    assert!(
        p.unit()
            .subsystems()
            .spells
            .execution
            .active_auto_repeat
            .is_none()
    );
    assert!(
        p.unit()
            .subsystems()
            .spells
            .current_spell(CurrentSpellSlot::Autorepeat)
            .is_none()
    );
}

#[tokio::test]
async fn wand_shoot_cancels_on_move_out_of_range_and_death_teardown_like_cpp() {
    let caster_guid = ObjectGuid::create_player(1, 89_102);
    let target_guid = ObjectGuid::create_creature_like_cpp(1, 0, 3_001, 89_202);
    let (mut session, send_rx, canonical) =
        setup_session(caster_guid, Position::new(0.0, 0.0, 0.0, 0.0));
    install_p2_189_catalogs(&mut session);
    equip_item(
        &canonical,
        caster_guid,
        EQUIPMENT_SLOT_RANGED,
        ObjectGuid::create_item(1, 89_302),
        ITEM_WAND,
        1,
        50,
        50,
    );
    spawn_creature(
        &canonical,
        target_guid,
        3_001,
        Position::new(20.0, 0.0, 0.0, 0.0),
        1_000,
    );

    let guid_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let catalogs = CreatureSpawnCatalogsLikeCpp::default();
    let cast_id = ObjectGuid::new(0, 2);

    // 1. Wand Shoot fires shot #1, then moving cancels + emits SMSG_CANCEL_AUTO_REPEAT.
    cast_spell(
        &mut session,
        &guid_gen,
        &catalogs,
        WAND_SHOOT_SPELL_ID_LIKE_CPP,
        target_guid,
        cast_id,
    )
    .await;
    assert_eq!(creature_hp(&canonical, target_guid), 925);
    let _ = drain_opcodes(&send_rx);
    {
        let mut guard = canonical.lock().unwrap();
        guard
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(caster_guid)
            .unwrap()
            .unit_mut()
            .set_movement_flags_like_cpp(MovementFlag::FORWARD);
    }
    tick_auto_repeat_spell_with_diff_like_cpp(&mut session, 100, &guid_gen, &catalogs).await;
    assert_eq!(drain_cancel_auto_repeat_guids(&send_rx), vec![caster_guid]);

    // 2. Out-of-range when ready cancels Wand Shoot + emits SMSG_CANCEL_AUTO_REPEAT.
    {
        let mut guard = canonical.lock().unwrap();
        let p = guard
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(caster_guid)
            .unwrap();
        p.unit_mut()
            .set_movement_flags_like_cpp(MovementFlag::empty());
        p.unit_mut()
            .set_attack_timer(WeaponAttackType::RangedAttack, 1_000);
    }
    cast_spell(
        &mut session,
        &guid_gen,
        &catalogs,
        WAND_SHOOT_SPELL_ID_LIKE_CPP,
        target_guid,
        cast_id,
    )
    .await;
    {
        let mut guard = canonical.lock().unwrap();
        guard
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_creature_mut(target_guid)
            .unwrap()
            .unit_mut()
            .world_mut()
            .relocate(Position::new(40.0, 0.0, 0.0, 0.0));
    }
    let _ = drain_opcodes(&send_rx);
    tick_auto_repeat_spell_with_diff_like_cpp(&mut session, 1_200, &guid_gen, &catalogs).await;
    assert_eq!(drain_cancel_auto_repeat_guids(&send_rx), vec![caster_guid]);

    // 3. Death/transfer teardown cancels both active_auto_repeat and pending_melee_spell.
    {
        let mut guard = canonical.lock().unwrap();
        let map = guard.find_map_mut(0, 0).unwrap().map_mut();
        map.get_typed_creature_mut(target_guid)
            .unwrap()
            .unit_mut()
            .world_mut()
            .relocate(Position::new(20.0, 0.0, 0.0, 0.0));
        map.get_typed_player_mut(caster_guid)
            .unwrap()
            .unit_mut()
            .set_attack_timer(WeaponAttackType::RangedAttack, 1_000);
    }
    cast_spell(
        &mut session,
        &guid_gen,
        &catalogs,
        WAND_SHOOT_SPELL_ID_LIKE_CPP,
        target_guid,
        cast_id,
    )
    .await;
    cast_spell(
        &mut session,
        &guid_gen,
        &catalogs,
        SPELL_HEROIC_STRIKE,
        target_guid,
        cast_id,
    )
    .await;
    let _ = drain_opcodes(&send_rx);
    teardown_player_spells_on_death_or_transfer_like_cpp(&mut session);
    assert_eq!(drain_cancel_auto_repeat_guids(&send_rx), vec![caster_guid]);
    let guard = canonical.lock().unwrap();
    let p = guard
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_player(caster_guid)
        .unwrap();
    assert!(
        p.unit()
            .subsystems()
            .spells
            .execution
            .active_auto_repeat
            .is_none()
    );
    assert!(
        p.unit()
            .subsystems()
            .spells
            .execution
            .pending_melee_spell
            .is_none()
    );
    assert!(
        p.unit()
            .subsystems()
            .spells
            .current_spell(CurrentSpellSlot::Melee)
            .is_none()
    );
}

#[tokio::test]
async fn on_next_swing_melee_spell_arms_replaces_cancels_and_fires_on_base_swing_like_cpp() {
    let caster_guid = ObjectGuid::create_player(1, 89_103);
    let target_guid = ObjectGuid::create_creature_like_cpp(1, 0, 3_002, 89_203);
    let (mut session, _send_rx, canonical) =
        setup_session(caster_guid, Position::new(0.0, 0.0, 0.0, 0.0));
    install_p2_189_catalogs(&mut session);
    spawn_creature(
        &canonical,
        target_guid,
        3_002,
        Position::new(2.0, 0.0, 0.0, 0.0),
        1_000,
    );

    let guid_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let catalogs = CreatureSpawnCatalogsLikeCpp::default();
    let cast_id = ObjectGuid::new(0, 3);

    // 1. Arming Heroic Strike does NOT deal immediate damage and sets CurrentSpellSlot::Melee.
    cast_spell(
        &mut session,
        &guid_gen,
        &catalogs,
        SPELL_HEROIC_STRIKE,
        target_guid,
        cast_id,
    )
    .await;
    assert_eq!(creature_hp(&canonical, target_guid), 1_000);
    {
        let guard = canonical.lock().unwrap();
        let p = guard
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(caster_guid)
            .unwrap();
        assert_eq!(
            p.unit()
                .subsystems()
                .spells
                .current_spell(CurrentSpellSlot::Melee)
                .map(|s| s.spell_id),
            Some(SPELL_HEROIC_STRIKE as u32)
        );
    }

    // 2. Arming Cleave replaces Heroic Strike; CMSG_CANCEL_CAST cancels it.
    cast_spell(
        &mut session,
        &guid_gen,
        &catalogs,
        SPELL_CLEAVE,
        target_guid,
        cast_id,
    )
    .await;
    {
        let guard = canonical.lock().unwrap();
        let p = guard
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(caster_guid)
            .unwrap();
        assert_eq!(
            p.unit()
                .subsystems()
                .spells
                .execution
                .pending_melee_spell
                .as_ref()
                .map(|m| m.spell_id),
            Some(SPELL_CLEAVE)
        );
    }
    let mut cancel_pkt = WorldPacket::new_empty();
    cancel_pkt.write_packed_guid(&cast_id);
    cancel_pkt.write_uint32(SPELL_CLEAVE as u32);
    dispatch_client_opcode(&mut session, ClientOpcodes::CancelCast, cancel_pkt).await;
    {
        let guard = canonical.lock().unwrap();
        let p = guard
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(caster_guid)
            .unwrap();
        assert!(
            p.unit()
                .subsystems()
                .spells
                .execution
                .pending_melee_spell
                .is_none()
        );
        assert!(
            p.unit()
                .subsystems()
                .spells
                .current_spell(CurrentSpellSlot::Melee)
                .is_none()
        );
    }

    // 3. Re-arm Heroic Strike -> ready non-extra BASE_ATTACK suppresses white swing and executes.
    cast_spell(
        &mut session,
        &guid_gen,
        &catalogs,
        SPELL_HEROIC_STRIKE,
        target_guid,
        cast_id,
    )
    .await;
    let (swings, _err) = {
        let mut guard = canonical.lock().unwrap();
        let p = guard
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(caster_guid)
            .unwrap();
        p.unit_mut()
            .set_attack_timer(WeaponAttackType::BaseAttack, 0);
        take_canonical_player_attack_swings_like_cpp(
            p,
            100,
            true,
            true,
            true,
            [RepresentedMeleeDamageBonusLikeCpp::NONE; 2],
            RepresentedArmorMitigationLikeCpp::NONE,
            (
                RepresentedMeleeAttackerFactsLikeCpp::default(),
                RepresentedMeleeVictimFactsLikeCpp::default(),
            ),
            RepresentedMeleeDamageTakenLikeCpp::NONE,
        )
        .expect("ready BASE_ATTACK swing processed")
    };
    assert!(
        swings.is_empty(),
        "CURRENT_MELEE_SPELL must suppress white main-hand swing"
    );
    assert!(
        execute_ready_on_next_swing_melee_spell_like_cpp(&mut session, &guid_gen, &catalogs).await
    );
    assert_eq!(creature_hp(&canonical, target_guid), 750);
    assert!(
        !execute_ready_on_next_swing_melee_spell_like_cpp(&mut session, &guid_gen, &catalogs).await
    );
}

#[tokio::test]
async fn ranged_weapon_dmg_ap_scaling_normalized_speeds_range_mod_and_check_items_like_cpp() {
    let caster_guid = ObjectGuid::create_player(1, 89_104);
    let target_guid = ObjectGuid::create_creature_like_cpp(1, 0, 3_003, 89_204);
    let (mut session, _send_rx, canonical) =
        setup_session(caster_guid, Position::new(0.0, 0.0, 0.0, 0.0));
    install_p2_189_catalogs(&mut session);
    spawn_creature(
        &canonical,
        target_guid,
        3_003,
        Position::new(34.0, 0.0, 0.0, 0.0),
        10_000,
    );

    {
        let mut guard = canonical.lock().unwrap();
        let p = guard
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(caster_guid)
            .unwrap();
        p.unit_mut()
            .set_weapon_damage(WeaponAttackType::BaseAttack, 100.0, 100.0);
        p.unit_mut()
            .set_weapon_damage(WeaponAttackType::RangedAttack, 200.0, 200.0);
        p.unit_mut()
            .set_base_attack_time_like_cpp(WeaponAttackType::BaseAttack, 2_000);
        p.unit_mut()
            .set_base_attack_time_like_cpp(WeaponAttackType::RangedAttack, 3_000);
        p.replace_effective_combat_stats_like_cpp(PlayerEffectiveCombatStatsLikeCpp {
            attack_power: 1_400,
            ranged_attack_power: 700,
            min_damage: 100.0,
            max_damage: 100.0,
            min_ranged_damage: 200.0,
            max_ranged_damage: 200.0,
            weapon_damage: [[100.0, 100.0], [0.0, 0.0], [200.0, 200.0]],
            weapon_damage_pct: [1.0, 1.0, 1.0],
            ..PlayerEffectiveCombatStatsLikeCpp::default()
        });
    }

    // 1. Spell::CheckItems ranged weapon & Thrown ammo checks.
    assert_eq!(
        check_ranged_weapon_and_ammo_like_cpp(&session, SPELL_AIMED_SHOT, 0),
        Err(SpellCastResult::EquippedItem)
    );
    equip_item(
        &canonical,
        caster_guid,
        EQUIPMENT_SLOT_RANGED,
        ObjectGuid::create_item(1, 89_401),
        ITEM_BOW,
        1,
        0,
        50,
    );
    assert_eq!(
        check_ranged_weapon_and_ammo_like_cpp(&session, SPELL_AIMED_SHOT, 0),
        Err(SpellCastResult::EquippedItem)
    );
    equip_item(
        &canonical,
        caster_guid,
        EQUIPMENT_SLOT_RANGED,
        ObjectGuid::create_item(1, 89_402),
        ITEM_THROWN,
        0,
        20,
        20,
    );
    assert_eq!(
        check_ranged_weapon_and_ammo_like_cpp(&session, SPELL_THROWN_SHOT, 0),
        Err(SpellCastResult::NoAmmo)
    );
    equip_item(
        &canonical,
        caster_guid,
        EQUIPMENT_SLOT_RANGED,
        ObjectGuid::create_item(1, 89_402),
        ITEM_THROWN,
        5,
        20,
        20,
    );
    assert_eq!(
        check_ranged_weapon_and_ammo_like_cpp(&session, SPELL_THROWN_SHOT, 0),
        Ok(())
    );

    let guid_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let catalogs = CreatureSpawnCatalogsLikeCpp::default();
    let visual = SpellCastVisual::default();
    let cast_id = ObjectGuid::new(0, 4);

    // 2. Normalized Thrown shot: 200 + (700 / 14) * 2.0 = 300.
    let hp0 = creature_hp(&canonical, target_guid);
    cast_spell(
        &mut session,
        &guid_gen,
        &catalogs,
        SPELL_THROWN_SHOT,
        target_guid,
        cast_id,
    )
    .await;
    assert_eq!(hp0 - creature_hp(&canonical, target_guid), 300);

    // 3. Bow (delay 3.0s, ItemRange 120.0 -> 36y max range):
    //    check_client_cast_prerequisites passes at 34y with Bow, fails without Bow.
    equip_item(
        &canonical,
        caster_guid,
        EQUIPMENT_SLOT_RANGED,
        ObjectGuid::create_item(1, 89_403),
        ITEM_BOW,
        1,
        50,
        50,
    );
    assert_eq!(
        check_ranged_weapon_and_ammo_like_cpp(&session, SPELL_AIMED_SHOT, 0),
        Ok(())
    );
    let aimed_info = spell_info(
        SPELL_AIMED_SHOT,
        spell_effect_types::SPELL_EFFECT_NORMALIZED_WEAPON_DMG,
        50,
    );
    let client_meta = SpellCastMetadata {
        from_client: true,
        ..SpellCastMetadata::default()
    };
    assert!(check_client_cast_prerequisites_like_cpp(
        &mut session,
        &aimed_info,
        cast_id,
        &visual,
        target_guid,
        None,
        0,
        true,
        client_meta
    ));
    clear_equip_slot(&canonical, caster_guid, EQUIPMENT_SLOT_RANGED);
    assert!(!check_client_cast_prerequisites_like_cpp(
        &mut session,
        &aimed_info,
        cast_id,
        &visual,
        target_guid,
        None,
        0,
        true,
        client_meta
    ));
    equip_item(
        &canonical,
        caster_guid,
        EQUIPMENT_SLOT_RANGED,
        ObjectGuid::create_item(1, 89_403),
        ITEM_BOW,
        1,
        50,
        50,
    );

    // Aimed Shot (bp = 50): 200 + (700 / 14) * 3.0 + 50 = 400 (ranged dmg + ranged AP + bow delay).
    let hp1 = creature_hp(&canonical, target_guid);
    cast_spell(
        &mut session,
        &guid_gen,
        &catalogs,
        SPELL_AIMED_SHOT,
        target_guid,
        cast_id,
    )
    .await;
    assert_eq!(hp1 - creature_hp(&canonical, target_guid), 400);

    // 4. Normalized melee speeds (BaseAttack 100, AP 1400): Dagger 1.7s=270, 1H 2.4s=340, 2H 3.3s=430.
    for (idx, (entry, expected)) in [
        (ITEM_DAGGER, 270_u64),
        (ITEM_SWORD_1H, 340),
        (ITEM_AXE_2H, 430),
    ]
    .into_iter()
    .enumerate()
    {
        equip_item(
            &canonical,
            caster_guid,
            EQUIPMENT_SLOT_MAINHAND,
            ObjectGuid::create_item(1, 89_500 + idx as i64),
            entry,
            1,
            50,
            50,
        );
        let before = creature_hp(&canonical, target_guid);
        cast_spell(
            &mut session,
            &guid_gen,
            &catalogs,
            SPELL_SINISTER_STRIKE,
            target_guid,
            cast_id,
        )
        .await;
        assert_eq!(
            before - creature_hp(&canonical, target_guid),
            expected,
            "entry {entry} normalized melee dmg"
        );
    }
}
