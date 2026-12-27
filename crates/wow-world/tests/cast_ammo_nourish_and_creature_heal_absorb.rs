// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.175 integration tests:
//! 1. `Spell::GetSpellCastDataAmmo` (`AmmoDisplayID` on `CAST_FLAG_PROJECTILE`):
//!    thrown ranged weapon display (including transmog appearance), broken ranged
//!    weapon rejection (`durability == 0`), and bow + aura `46699` ("Requires No Ammo")
//!    -> `5996`.
//! 2. Druid **Nourish** (`SPELLFAMILY_DRUID`, `SpellFamilyFlags[1] & 0x0200_0000`)
//!    `+20%` healing-taken bonus (`Unit.cpp:7242-7249`) on both player and creature
//!    targets carrying Rejuvenation / Regrowth / Lifebloom / Wild Growth, while
//!    ignoring non-Druid periodic heals and non-Nourish Druid heals.
//! 3. Canonical creature `Unit::CalcHealAbsorb` across DB2-backed
//!    `runtime_applications_like_cpp` shields and `SMSG_SPELL_HEAL_ABSORB_LOG`
//!    publication on both direct heals and periodic HoT ticks (player & creature).

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use wow_constants::{DeathState, ItemModifier, ServerOpcodes};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::item::{
    ItemAppearanceEntry, ItemAppearanceStore, ItemModifiedAppearanceEntry,
    ItemModifiedAppearanceStore, ItemRecord, ItemStore,
};
use wow_data::spell::{aura_types, spell_effect_types};
use wow_data::{
    DifficultyStore, EffectiveCoreSpellDb2StoresLikeCpp, SpellCastTimesStore,
    SpellCastingRequirementsStore, SpellCategoriesStore, SpellClassOptionsEntry,
    SpellClassOptionsStore, SpellCooldownsStore, SpellEffectDb2Entry, SpellEffectDb2Store,
    SpellEffectInfo, SpellInfo, SpellInterruptsStore, SpellMiscEntry, SpellMiscStore,
    SpellPowerDifficultyStore, SpellPowerStore, SpellShapeshiftStore, SpellStore,
};
use wow_entities::{
    AppliedAuraRef, AuraApplicationLikeCpp, Creature, EQUIPMENT_SLOT_RANGED, Item, MapObjectRecord,
    Player, PlayerInventoryItem, SpellCastMetadata,
};
use wow_map::MapManager;
use wow_packet::WorldPacket;
use wow_world::session::WorldSession;
use wow_world::session::registry::build_dispatch_table;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp,
};
use wow_world_core::session::mailbox::{
    DurableCreatureRuntimeCommandsLikeCpp, SharedClientVisibleGuidsLikeCpp,
    SharedClientVisibleTransportsLikeCpp,
};
use wow_world_core::session::{SessionHubHostLikeCpp, SessionState};
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;
use wow_world_spell::{
    PlayerCastPublicationPhaseLikeCpp, apply_heal, execute_server_triggered_spell_like_cpp,
    player_cast_publication_like_cpp, tick_periodic_auras_like_cpp,
};

const CAST_FLAG_PROJECTILE_LIKE_CPP: u32 = 0x0000_0020;
const SPELL_ATTR0_USES_RANGED_SLOT_LIKE_CPP: u32 = 0x0000_0002;
const INVTYPE_RANGED_LIKE_CPP: i8 = 15;
const INVTYPE_THROWN_LIKE_CPP: i8 = 25;
const SPELL_REQUIRES_NO_AMMO_LIKE_CPP: i32 = 46_699;
const NORMAL_ARROW_DISPLAY_ID_LIKE_CPP: i32 = 5_996;
const SPELLFAMILY_PRIEST_LIKE_CPP: u8 = 6;
const SPELLFAMILY_DRUID_LIKE_CPP: u8 = 7;

fn db2_eff(
    id: u32,
    spell_id: u32,
    effect: u32,
    aura_type: i32,
    base_points: i32,
    misc_value: [i32; 2],
    period_ms: i32,
) -> SpellEffectDb2Entry {
    SpellEffectDb2Entry {
        id,
        spell_id,
        difficulty_id: 0,
        effect_index: 0,
        effect,
        effect_aura: aura_type as i16,
        effect_amplitude: 0.0,
        effect_attributes: 0,
        effect_aura_period: period_ms,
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
        effect_base_points: base_points,
        effect_die_sides: 0,
        effect_misc_value: misc_value,
        effect_radius_index: [0; 2],
        effect_spell_class_mask: [0; 4],
        implicit_target: [6, 0],
    }
}

fn spell_info(
    spell_id: i32,
    effect: u32,
    aura_type: i32,
    base_points: i32,
    misc_value_1: i32,
    amplitude_ms: f32,
) -> SpellInfo {
    SpellInfo {
        spell_id,
        cast_time_ms: 0,
        cooldown_ms: 0,
        recovery_time_ms: 0,
        effect_type: effect,
        effect_base_points: base_points,
        effect_bonus_coefficient: 0.0,
        aura_type: (aura_type != 0).then_some(aura_type),
        display_flags: 0,
        requires_spell_focus: 0,
        power_costs: Vec::new(),
        effects: vec![SpellEffectInfo {
            effect_index: 0,
            effect,
            effect_aura: aura_type,
            effect_amplitude: amplitude_ms,
            effect_base_points: base_points,
            effect_misc_value_1: misc_value_1,
            ..Default::default()
        }],
    }
}

fn runtime_aura(slot: u8, spell_id: i32, caster_guid: ObjectGuid) -> AuraApplicationLikeCpp {
    AuraApplicationLikeCpp {
        spell_id,
        difficulty_id: 0,
        caster_guid,
        slot,
        duration_total: 60_000,
        duration_remaining: 60_000,
        stack_count: 1,
        aura_flags: 0,
        effect_mask: 0b01,
        aura_interrupt_flags: 0,
        aura_interrupt_flags2: 0,
        represented_effect: None,
        represented_amount: 0,
        represented_effect_amounts: Vec::new(),
        represented_misc_value: None,
        represented_multiplier: 1.0,
        applied_at: Instant::now(),
    }
}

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

fn setup_session(
    account_id: u32,
    player_guid: ObjectGuid,
    class_id: u8,
    spell_store: Arc<SpellStore>,
    spell_misc_store: Option<Arc<SpellMiscStore>>,
    class_options: Arc<SpellClassOptionsStore>,
) -> (
    WorldSession,
    flume::Receiver<Vec<u8>>,
    Arc<Mutex<MapManager>>,
    Arc<PlayerRegistry>,
) {
    let (_in_tx, packet_rx) = flume::bounded(16);
    let (send_tx, send_rx) = flume::unbounded();
    let (realm_tx, _realm_rx) = flume::unbounded();
    let (cmd_tx, _cmd_rx) = flume::unbounded();
    let (phase_tx, _phase_rx) = flume::unbounded();

    let mut session = WorldSession::new(
        account_id,
        format!("P2175Tester{account_id}"),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
        packet_rx,
        send_tx.clone(),
        build_dispatch_table(),
    );

    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let pos = Position::new(10.0, 10.0, 0.0, 0.0);
    let handle = {
        let mut mgr = manager.lock().unwrap();
        let entry = mgr.create_world_map(0, 0);
        let mut player = Player::new(Some(u64::from(account_id)), false);
        player
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(player_guid);
        player.unit_mut().world_mut().set_map(0, 0).unwrap();
        player.unit_mut().world_mut().relocate(pos);
        player.unit_mut().world_mut().object_mut().add_to_world();
        player.unit_mut().set_class(class_id);
        player.unit_mut().set_death_state(DeathState::Alive);
        player.unit_mut().set_level(80);
        player.unit_mut().set_max_health(10_000);
        player.unit_mut().set_health(5_000);
        entry
            .map_mut()
            .insert_map_object_record(MapObjectRecord::new_player(player).unwrap())
            .unwrap();
        mgr.adopt_active_player_like_cpp(player_guid).unwrap()
    };

    let registry = Arc::new(PlayerRegistry::new());
    let identity = PlayerDirectoryIdentityLikeCpp::new_with_bnet(
        &format!("Hero{account_id}"),
        account_id,
        0,
        0,
        1,
        class_id,
        0,
        2,
        "enUS",
        Some(handle),
    );
    let _ = registry.register_or_replace(
        player_guid,
        PlayerSessionRegistrationLikeCpp {
            identity,
            placement: PlayerDirectoryPlacementLikeCpp {
                position: pos,
                map_id: 0,
                instance_id: 0,
                is_in_world: true,
                level: 80,
                is_alive: true,
            },
            active_loot_rolls: Vec::new(),
            send_tx,
            realm_send_tx: realm_tx.clone(),
            command_tx: cmd_tx,
            session_phase_tx: phase_tx,
            durable_creature_runtime_commands_like_cpp: Arc::new(Mutex::new(
                DurableCreatureRuntimeCommandsLikeCpp::default(),
            )),
            client_visible_guids_like_cpp: SharedClientVisibleGuidsLikeCpp::default(),
            client_visible_transports_like_cpp: SharedClientVisibleTransportsLikeCpp::default(),
            advanced_combat_logging_enabled_like_cpp: Arc::new(AtomicBool::new(false)),
            visibility_refresh_pending_like_cpp: Arc::new(AtomicBool::new(false)),
        },
        Default::default(),
    );

    session.set_player_registry(Arc::clone(&registry));
    session.set_canonical_map_manager(Arc::clone(&manager));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(player_guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = 0;
        core.install_realm_send_channel_for_test(realm_tx);
    }
    session.set_state(SessionState::LoggedIn);
    wow_world_spell::set_player_aura_authority_complete_like_cpp(&mut session, true);
    session.set_spell_store(Arc::clone(&spell_store));
    if let Some(misc_store) = spell_misc_store {
        session.set_spell_misc_store(misc_store);
    }
    session.set_spell_class_options_store(class_options);
    session.set_difficulty_store(Arc::new(DifficultyStore::from_ids([])));
    session.set_creature_spawn_catalogs_like_cpp(Arc::new(
        CreatureSpawnCatalogsLikeCpp::empty_like_cpp(),
    ));

    (session, send_rx, manager, registry)
}

fn spawn_creature(guid: ObjectGuid, hp: u64, max_hp: u64) -> Creature {
    let mut c = Creature::new(false);
    c.unit_mut().world_mut().object_mut().create(guid);
    c.unit_mut().world_mut().set_map(0, 0).unwrap();
    c.unit_mut()
        .world_mut()
        .relocate(Position::new(12.0, 10.0, 0.0, 0.0));
    c.unit_mut().world_mut().object_mut().add_to_world();
    c.unit_mut().set_death_state(DeathState::Alive);
    c.unit_mut().set_level(80);
    c.unit_mut().set_max_health(max_hp);
    c.unit_mut().set_health(hp);
    c.set_ai_identity_runtime(2001, 14, 0, 0);
    c
}

#[test]
fn cast_ammo_display_id_resolves_thrown_transmog_broken_and_no_ammo_aura() {
    const SPELL_THROW_OR_SHOOT: u32 = 175_001;
    const ITEM_THROWN: u32 = 25_873;
    const ITEM_BOW: u32 = 25_874;
    const DISPLAY_THROWN_BASE: u32 = 44_401;
    const DISPLAY_THROWN_TRANSMOG: u32 = 55_502;
    const MOD_APP_THROWN_BASE: u32 = 70_001;
    const MOD_APP_THROWN_TRANSMOG: u32 = 70_002;
    const APP_THROWN_BASE: u32 = 80_001;
    const APP_THROWN_TRANSMOG: u32 = 80_002;

    let mut base = wow_world_test_support::spell_catalog::canonical_spell_store([
        (SPELL_THROW_OR_SHOOT, 0),
        (SPELL_REQUIRES_NO_AMMO_LIKE_CPP as u32, 0),
    ]);
    let shoot_spell = spell_info(
        SPELL_THROW_OR_SHOOT as i32,
        spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
        0,
        100,
        0,
        0.0,
    );
    base.insert(SPELL_THROW_OR_SHOOT as i32, shoot_spell.clone());
    let mut attrs = [0_i32; 15];
    attrs[0] = SPELL_ATTR0_USES_RANGED_SLOT_LIKE_CPP as i32;
    let spell_store = Arc::new(base.hydrate_effective_core_db2_like_cpp(
        EffectiveCoreSpellDb2StoresLikeCpp::new(
            SpellCategoriesStore::from_entries([]),
            SpellMiscStore::from_entries([SpellMiscEntry {
                id: 1,
                spell_id: SPELL_THROW_OR_SHOOT,
                attributes: attrs,
                school_mask: 0x01,
                ..Default::default()
            }]),
            SpellEffectDb2Store::from_entries([db2_eff(
                1,
                SPELL_THROW_OR_SHOOT,
                spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
                0,
                100,
                [0, 0],
                0,
            )]),
            SpellShapeshiftStore::from_entries([]),
            SpellInterruptsStore::from_entries([]),
            SpellCastTimesStore::from_entries([]),
            SpellCooldownsStore::from_entries([]),
            SpellCastingRequirementsStore::from_entries([]),
            SpellPowerStore::from_entries([]),
            SpellPowerDifficultyStore::from_entries([]),
        ),
    ));

    let item_store = Arc::new(ItemStore::from_records([
        ItemRecord {
            id: ITEM_THROWN,
            class_id: 2,
            subclass_id: 16,
            material: 1,
            inventory_type: INVTYPE_THROWN_LIKE_CPP,
            sheathe_type: 0,
            random_select: 0,
            random_suffix_group_id: 0,
            scaling_stat_distribution_id: 0,
            scaling_stat_value: 0,
        },
        ItemRecord {
            id: ITEM_BOW,
            class_id: 2,
            subclass_id: 2,
            material: 1,
            inventory_type: INVTYPE_RANGED_LIKE_CPP,
            sheathe_type: 0,
            random_select: 0,
            random_suffix_group_id: 0,
            scaling_stat_distribution_id: 0,
            scaling_stat_value: 0,
        },
    ]));
    let mod_app_store = Arc::new(ItemModifiedAppearanceStore::from_entries([
        ItemModifiedAppearanceEntry {
            id: MOD_APP_THROWN_BASE,
            item_id: ITEM_THROWN as i32,
            item_appearance_modifier_id: 0,
            item_appearance_id: APP_THROWN_BASE as i32,
            order_index: 0,
            transmog_source_type_enum: 0,
        },
        ItemModifiedAppearanceEntry {
            id: MOD_APP_THROWN_TRANSMOG,
            item_id: 99_999,
            item_appearance_modifier_id: 0,
            item_appearance_id: APP_THROWN_TRANSMOG as i32,
            order_index: 0,
            transmog_source_type_enum: 0,
        },
    ]));
    let app_store = Arc::new(ItemAppearanceStore::from_entries([
        ItemAppearanceEntry {
            id: APP_THROWN_BASE,
            display_type: 0,
            item_display_info_id: DISPLAY_THROWN_BASE as i32,
            default_icon_file_data_id: 0,
            ui_order: 0,
        },
        ItemAppearanceEntry {
            id: APP_THROWN_TRANSMOG,
            display_type: 0,
            item_display_info_id: DISPLAY_THROWN_TRANSMOG as i32,
            default_icon_file_data_id: 0,
            ui_order: 0,
        },
    ]));

    let player_guid = ObjectGuid::create_player(0, 17501);
    let (mut session, _rx, manager, _reg) = setup_session(
        17501,
        player_guid,
        3, // Hunter
        Arc::clone(&spell_store),
        None,
        Arc::new(SpellClassOptionsStore::from_entries([])),
    );
    {
        let cat = wow_world_quest::QuestItemStorageHostLikeCpp::catalogs_mut(&mut session);
        cat.items.store = Some(item_store);
        cat.items.modified_appearance_store = Some(mod_app_store);
        cat.items.appearance_store = Some(app_store);
    }

    let meta = SpellCastMetadata::default();
    let sample = |session: &WorldSession| {
        player_cast_publication_like_cpp(
            session,
            &shoot_spell,
            &meta,
            PlayerCastPublicationPhaseLikeCpp::Start { timed: true },
        )
    };

    // 1. No ranged weapon equipped -> CAST_FLAG_PROJECTILE set, AmmoDisplayID = 0.
    let (d0, f0) = sample(&session);
    assert_ne!(f0 & CAST_FLAG_PROJECTILE_LIKE_CPP, 0);
    assert_eq!(d0.ammo_display_id, Some(0));

    // 2. Equipped thrown weapon -> resolves base ItemDisplayInfoID.
    let thrown_guid = ObjectGuid::create_item(0, 175_101);
    {
        let mut guard = manager.lock().unwrap();
        let player = guard
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(player_guid)
            .unwrap();
        let mut item = Item::new(0);
        item.object_mut().create(thrown_guid);
        item.object_mut().set_entry(ITEM_THROWN);
        item.set_owner_guid(player_guid);
        item.set_max_durability(30);
        item.set_durability(30);
        let inv = player.inventory_runtime_mut_like_cpp();
        inv.item_objects_mut().insert(thrown_guid, item);
        inv.inventory_items_mut().insert(
            EQUIPMENT_SLOT_RANGED,
            PlayerInventoryItem {
                guid: thrown_guid,
                entry_id: ITEM_THROWN,
                db_guid: 175_101,
                inventory_type: Some(INVTYPE_THROWN_LIKE_CPP as u8),
            },
        );
    }
    let (d1, _) = sample(&session);
    assert_eq!(d1.ammo_display_id, Some(DISPLAY_THROWN_BASE as i32));

    // 3. Transmogged thrown weapon -> resolves transmog display ID.
    {
        let mut guard = manager.lock().unwrap();
        let player = guard
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(player_guid)
            .unwrap();
        player
            .inventory_runtime_mut_like_cpp()
            .item_objects_mut()
            .get_mut(&thrown_guid)
            .unwrap()
            .set_modifier(
                ItemModifier::TransmogAppearanceAllSpecs,
                MOD_APP_THROWN_TRANSMOG,
            );
    }
    let (d2, _) = sample(&session);
    assert_eq!(d2.ammo_display_id, Some(DISPLAY_THROWN_TRANSMOG as i32));

    // 4. Broken thrown weapon (`durability == 0`) -> GetWeaponForAttack returns null -> 0.
    {
        let mut guard = manager.lock().unwrap();
        let player = guard
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(player_guid)
            .unwrap();
        player
            .inventory_runtime_mut_like_cpp()
            .item_objects_mut()
            .get_mut(&thrown_guid)
            .unwrap()
            .set_durability(0);
    }
    let (d3, _) = sample(&session);
    assert_eq!(d3.ammo_display_id, Some(0));

    // 5. Equipped bow WITHOUT aura 46699 -> 0; WITH aura 46699 ("Requires No Ammo") -> 5996.
    let bow_guid = ObjectGuid::create_item(0, 175_102);
    {
        let mut guard = manager.lock().unwrap();
        let player = guard
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(player_guid)
            .unwrap();
        let mut bow = Item::new(0);
        bow.object_mut().create(bow_guid);
        bow.object_mut().set_entry(ITEM_BOW);
        bow.set_owner_guid(player_guid);
        bow.set_max_durability(50);
        bow.set_durability(50);
        let inv = player.inventory_runtime_mut_like_cpp();
        inv.item_objects_mut().insert(bow_guid, bow);
        inv.inventory_items_mut().insert(
            EQUIPMENT_SLOT_RANGED,
            PlayerInventoryItem {
                guid: bow_guid,
                entry_id: ITEM_BOW,
                db_guid: 175_102,
                inventory_type: Some(INVTYPE_RANGED_LIKE_CPP as u8),
            },
        );
    }
    let (d4, _) = sample(&session);
    assert_eq!(d4.ammo_display_id, Some(0));

    {
        let mut guard = manager.lock().unwrap();
        let player = guard
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(player_guid)
            .unwrap();
        player
            .unit_mut()
            .subsystems_mut()
            .auras
            .insert_runtime_application_like_cpp(runtime_aura(
                0,
                SPELL_REQUIRES_NO_AMMO_LIKE_CPP,
                player_guid,
            ));
    }
    let (d5, _) = sample(&session);
    assert_eq!(d5.ammo_display_id, Some(NORMAL_ARROW_DISPLAY_ID_LIKE_CPP));
}

#[tokio::test]
async fn druid_nourish_gains_twenty_pct_healing_with_druid_hot_on_player_and_creature() {
    const SPELL_NOURISH: u32 = 50_464;
    const SPELL_HEALING_TOUCH: u32 = 5_185;
    const SPELL_REJUVENATION: u32 = 774;
    const SPELL_LIFEBLOOM: u32 = 33_763;
    const SPELL_PRIEST_RENEW: u32 = 139;

    let mut base = wow_world_test_support::spell_catalog::canonical_spell_store([
        (SPELL_NOURISH, 0),
        (SPELL_HEALING_TOUCH, 0),
        (SPELL_REJUVENATION, 0),
        (SPELL_LIFEBLOOM, 0),
        (SPELL_PRIEST_RENEW, 0),
    ]);
    base.insert(
        SPELL_NOURISH as i32,
        spell_info(
            SPELL_NOURISH as i32,
            spell_effect_types::SPELL_EFFECT_HEAL,
            0,
            1_000,
            0,
            0.0,
        ),
    );
    base.insert(
        SPELL_HEALING_TOUCH as i32,
        spell_info(
            SPELL_HEALING_TOUCH as i32,
            spell_effect_types::SPELL_EFFECT_HEAL,
            0,
            1_000,
            0,
            0.0,
        ),
    );
    base.insert(
        SPELL_REJUVENATION as i32,
        spell_info(
            SPELL_REJUVENATION as i32,
            spell_effect_types::SPELL_EFFECT_APPLY_AURA,
            aura_types::SPELL_AURA_PERIODIC_HEAL,
            200,
            0,
            3_000.0,
        ),
    );
    base.insert(
        SPELL_LIFEBLOOM as i32,
        spell_info(
            SPELL_LIFEBLOOM as i32,
            spell_effect_types::SPELL_EFFECT_APPLY_AURA,
            aura_types::SPELL_AURA_PERIODIC_HEAL,
            150,
            0,
            1_000.0,
        ),
    );
    base.insert(
        SPELL_PRIEST_RENEW as i32,
        spell_info(
            SPELL_PRIEST_RENEW as i32,
            spell_effect_types::SPELL_EFFECT_APPLY_AURA,
            aura_types::SPELL_AURA_PERIODIC_HEAL,
            200,
            0,
            3_000.0,
        ),
    );
    let mut cant_crit = [0_i32; 15];
    cant_crit[2] = wow_data::spell::attributes::SPELL_ATTR2_CANT_CRIT as i32;
    let misc_entries = vec![
        SpellMiscEntry {
            id: 1,
            spell_id: SPELL_NOURISH,
            attributes: cant_crit,
            school_mask: 0x08,
            ..Default::default()
        },
        SpellMiscEntry {
            id: 2,
            spell_id: SPELL_HEALING_TOUCH,
            attributes: cant_crit,
            school_mask: 0x08,
            ..Default::default()
        },
    ];
    let misc_store = Arc::new(SpellMiscStore::from_entries(misc_entries.clone()));
    let spell_store = Arc::new(base.hydrate_effective_core_db2_like_cpp(
        EffectiveCoreSpellDb2StoresLikeCpp::new(
            SpellCategoriesStore::from_entries([]),
            SpellMiscStore::from_entries(misc_entries),
            SpellEffectDb2Store::from_entries([
                db2_eff(
                    1,
                    SPELL_NOURISH,
                    spell_effect_types::SPELL_EFFECT_HEAL,
                    0,
                    1_000,
                    [0, 0],
                    0,
                ),
                db2_eff(
                    2,
                    SPELL_HEALING_TOUCH,
                    spell_effect_types::SPELL_EFFECT_HEAL,
                    0,
                    1_000,
                    [0, 0],
                    0,
                ),
                db2_eff(
                    3,
                    SPELL_REJUVENATION,
                    spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                    aura_types::SPELL_AURA_PERIODIC_HEAL,
                    200,
                    [0, 0],
                    3_000,
                ),
                db2_eff(
                    4,
                    SPELL_LIFEBLOOM,
                    spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                    aura_types::SPELL_AURA_PERIODIC_HEAL,
                    150,
                    [0, 0],
                    1_000,
                ),
                db2_eff(
                    5,
                    SPELL_PRIEST_RENEW,
                    spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                    aura_types::SPELL_AURA_PERIODIC_HEAL,
                    200,
                    [0, 0],
                    3_000,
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

    let class_options = Arc::new(SpellClassOptionsStore::from_entries([
        SpellClassOptionsEntry {
            id: 1,
            spell_id: SPELL_NOURISH as i32,
            modal_next_spell: 0,
            spell_class_set: SPELLFAMILY_DRUID_LIKE_CPP,
            spell_class_mask: [0, 0x0200_0000, 0, 0],
        },
        SpellClassOptionsEntry {
            id: 2,
            spell_id: SPELL_HEALING_TOUCH as i32,
            modal_next_spell: 0,
            spell_class_set: SPELLFAMILY_DRUID_LIKE_CPP,
            spell_class_mask: [0x0000_0020, 0, 0, 0],
        },
        SpellClassOptionsEntry {
            id: 3,
            spell_id: SPELL_REJUVENATION as i32,
            modal_next_spell: 0,
            spell_class_set: SPELLFAMILY_DRUID_LIKE_CPP,
            spell_class_mask: [0x0000_0010, 0, 0, 0],
        },
        SpellClassOptionsEntry {
            id: 4,
            spell_id: SPELL_LIFEBLOOM as i32,
            modal_next_spell: 0,
            spell_class_set: SPELLFAMILY_DRUID_LIKE_CPP,
            spell_class_mask: [0, 0x0000_0010, 0, 0],
        },
        SpellClassOptionsEntry {
            id: 5,
            spell_id: SPELL_PRIEST_RENEW as i32,
            modal_next_spell: 0,
            spell_class_set: SPELLFAMILY_PRIEST_LIKE_CPP,
            spell_class_mask: [0x0000_0040, 0, 0, 0],
        },
    ]));

    let player_guid = ObjectGuid::create_player(0, 17502);
    let ally_guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 0, 0, 0, 2001, 17502);
    let (mut session, _rx, manager, _reg) = setup_session(
        17502,
        player_guid,
        11, // Druid
        spell_store,
        Some(misc_store),
        class_options,
    );

    // Put Priest Renew on player (must NOT trigger Druid Nourish +20%) and spawn creature ally.
    {
        let mut guard = manager.lock().unwrap();
        let map = guard.find_map_mut(0, 0).unwrap().map_mut();
        let player = map.get_typed_player_mut(player_guid).unwrap();
        player.unit_mut().set_health(2_000);
        player
            .unit_mut()
            .subsystems_mut()
            .auras
            .insert_runtime_application_like_cpp(runtime_aura(
                0,
                SPELL_PRIEST_RENEW as i32,
                player_guid,
            ));

        let mut ally = spawn_creature(ally_guid, 2_000, 10_000);
        let lifebloom = AppliedAuraRef::new(SPELL_LIFEBLOOM, player_guid, 0, 1);
        ally.unit_mut()
            .subsystems_mut()
            .auras
            .applied_aura_types
            .entry(aura_types::SPELL_AURA_PERIODIC_HEAL)
            .or_default()
            .push(lifebloom);
        map.insert_map_object_record(MapObjectRecord::new_creature(ally).unwrap())
            .unwrap();
    }

    // 1. Player with only Priest Renew -> Nourish heals unboosted 1000 (2000 -> 3000).
    apply_heal(&mut session, Some(SPELL_NOURISH as i32), player_guid, 1_000)
        .await
        .unwrap();
    let player_hp_1 = manager
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_player(player_guid)
        .unwrap()
        .unit()
        .data()
        .health;
    assert_eq!(player_hp_1, 3_000);

    // 2. Add Druid Rejuvenation on player -> Nourish heals +20% = 1200 (3000 -> 4200).
    {
        let mut guard = manager.lock().unwrap();
        let player = guard
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(player_guid)
            .unwrap();
        player
            .unit_mut()
            .subsystems_mut()
            .auras
            .insert_runtime_application_like_cpp(runtime_aura(
                1,
                SPELL_REJUVENATION as i32,
                player_guid,
            ));
    }
    apply_heal(&mut session, Some(SPELL_NOURISH as i32), player_guid, 1_000)
        .await
        .unwrap();
    let player_hp_2 = manager
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_player(player_guid)
        .unwrap()
        .unit()
        .data()
        .health;
    assert_eq!(player_hp_2 - player_hp_1, 1_200);

    // 3. Creature ally with Lifebloom -> Nourish heals +20% (1200), Healing Touch heals 1000.
    apply_heal(&mut session, Some(SPELL_NOURISH as i32), ally_guid, 1_000)
        .await
        .unwrap();
    let ally_hp_1 = manager
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_creature(ally_guid)
        .unwrap()
        .current_health();
    assert_eq!(ally_hp_1 - 2_000, 1_200);

    apply_heal(
        &mut session,
        Some(SPELL_HEALING_TOUCH as i32),
        ally_guid,
        1_000,
    )
    .await
    .unwrap();
    let ally_hp_2 = manager
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_creature(ally_guid)
        .unwrap()
        .current_health();
    assert_eq!(ally_hp_2 - ally_hp_1, 1_000);
}

#[tokio::test]
async fn creature_heal_absorb_consumes_runtime_applications_and_periodic_emits_log() {
    const SPELL_NECROTIC_ABSORB: u32 = 175_301;
    const SPELL_DIRECT_HEAL: u32 = 175_302;
    const SPELL_PERIODIC_HOT: u32 = 175_303;

    let mut base = wow_world_test_support::spell_catalog::canonical_spell_store([
        (SPELL_NECROTIC_ABSORB, 0),
        (SPELL_DIRECT_HEAL, 0),
        (SPELL_PERIODIC_HOT, 0),
    ]);
    base.insert(
        SPELL_NECROTIC_ABSORB as i32,
        spell_info(
            SPELL_NECROTIC_ABSORB as i32,
            spell_effect_types::SPELL_EFFECT_APPLY_AURA,
            aura_types::SPELL_AURA_SCHOOL_HEAL_ABSORB,
            300,
            0x08, // Nature school mask
            0.0,
        ),
    );
    base.insert(
        SPELL_DIRECT_HEAL as i32,
        spell_info(
            SPELL_DIRECT_HEAL as i32,
            spell_effect_types::SPELL_EFFECT_HEAL,
            0,
            200,
            0,
            0.0,
        ),
    );
    base.insert(
        SPELL_PERIODIC_HOT as i32,
        spell_info(
            SPELL_PERIODIC_HOT as i32,
            spell_effect_types::SPELL_EFFECT_APPLY_AURA,
            aura_types::SPELL_AURA_PERIODIC_HEAL,
            150,
            0,
            1_000.0,
        ),
    );
    let mut cant_crit = [0_i32; 15];
    cant_crit[2] = wow_data::spell::attributes::SPELL_ATTR2_CANT_CRIT as i32;
    let misc_entries = vec![
        SpellMiscEntry {
            id: 1,
            spell_id: SPELL_DIRECT_HEAL,
            attributes: cant_crit,
            school_mask: 0x08,
            ..Default::default()
        },
        SpellMiscEntry {
            id: 2,
            spell_id: SPELL_PERIODIC_HOT,
            school_mask: 0x08,
            ..Default::default()
        },
    ];
    let misc_store = Arc::new(SpellMiscStore::from_entries(misc_entries.clone()));
    let spell_store = Arc::new(base.hydrate_effective_core_db2_like_cpp(
        EffectiveCoreSpellDb2StoresLikeCpp::new(
            SpellCategoriesStore::from_entries([]),
            SpellMiscStore::from_entries(misc_entries),
            SpellEffectDb2Store::from_entries([
                db2_eff(
                    1,
                    SPELL_NECROTIC_ABSORB,
                    spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                    aura_types::SPELL_AURA_SCHOOL_HEAL_ABSORB,
                    300,
                    [0x08, 0],
                    0,
                ),
                db2_eff(
                    2,
                    SPELL_PERIODIC_HOT,
                    spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                    aura_types::SPELL_AURA_PERIODIC_HEAL,
                    150,
                    [0, 0],
                    1_000,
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

    let player_guid = ObjectGuid::create_player(0, 17503);
    let absorb_caster = ObjectGuid::create_player(0, 17599);
    let ally_guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 0, 0, 0, 2001, 17503);
    let (mut session, send_rx, manager, _reg) = setup_session(
        17503,
        player_guid,
        11,
        spell_store,
        Some(misc_store),
        Arc::new(SpellClassOptionsStore::from_entries([])),
    );

    // Install DB2-backed runtime_application heal-absorb (300) ONLY (no applied_auras!) on creature ally,
    // plus a periodic HoT (150 every 1000ms) on both creature ally and player (who also has a 100 absorb).
    {
        let mut guard = manager.lock().unwrap();
        let map = guard.find_map_mut(0, 0).unwrap().map_mut();
        let mut ally = spawn_creature(ally_guid, 5_000, 10_000);
        ally.unit_mut()
            .subsystems_mut()
            .auras
            .insert_runtime_application_like_cpp(runtime_aura(
                5,
                SPELL_NECROTIC_ABSORB as i32,
                absorb_caster,
            ));
        map.insert_map_object_record(MapObjectRecord::new_creature(ally).unwrap())
            .unwrap();

        let player = map.get_typed_player_mut(player_guid).unwrap();
        let mut p_abs = runtime_aura(0, SPELL_NECROTIC_ABSORB as i32, absorb_caster);
        p_abs
            .represented_effect_amounts
            .push(wow_entities::RepresentedAuraEffectAmountLikeCpp {
                effect_index: 0,
                amount: 100,
            });
        player
            .unit_mut()
            .subsystems_mut()
            .auras
            .insert_runtime_application_like_cpp(p_abs);
        player
            .unit_mut()
            .subsystems_mut()
            .auras
            .insert_runtime_application_like_cpp(runtime_aura(
                1,
                SPELL_PERIODIC_HOT as i32,
                player_guid,
            ));
    }

    let parse_heal_absorb_log =
        |raw: &[u8]| -> (ObjectGuid, ObjectGuid, ObjectGuid, i32, i32, i32, i32) {
            let mut p = WorldPacket::from_bytes(&raw[2..]);
            let target = p.read_packed_guid().unwrap();
            let caster = p.read_packed_guid().unwrap();
            let healer = p.read_packed_guid().unwrap();
            let absorb_sid = p.read_int32().unwrap();
            let absorbed_sid = p.read_int32().unwrap();
            let absorbed = p.read_int32().unwrap();
            let orig_heal = p.read_int32().unwrap();
            (
                target,
                caster,
                healer,
                absorb_sid,
                absorbed_sid,
                absorbed,
                orig_heal,
            )
        };

    // 1. Direct heal (200) against creature runtime_application heal-absorb (300) -> 200 absorbed, 100 left.
    let _ = drain_opcodes(&send_rx);
    apply_heal(&mut session, Some(SPELL_DIRECT_HEAL as i32), ally_guid, 200)
        .await
        .unwrap();

    let hp_after_direct = manager
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_creature(ally_guid)
        .unwrap()
        .current_health();
    assert_eq!(hp_after_direct, 5_000, "full 200 direct heal absorbed");

    let frames1 = drain_opcodes(&send_rx);
    let (_, raw_log1) = frames1
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::SpellHealAbsorbLog as u16)
        .expect("direct creature heal absorb emits SpellHealAbsorbLog");
    let log1 = parse_heal_absorb_log(raw_log1);
    assert_eq!(
        log1,
        (
            ally_guid,
            absorb_caster,
            player_guid,
            SPELL_NECROTIC_ABSORB as i32,
            SPELL_DIRECT_HEAL as i32,
            200,
            200
        )
    );

    // 2. Apply periodic HoT (150 every 1000ms) to creature via real spell execution,
    //    then tick 1000ms: drains remaining 100 on creature (+50 HP, removes slot 0)
    //    AND drains 100 on player (+50 HP), emitting SpellHealAbsorbLog for BOTH!
    let guid_gen = ObjectGuidGenerator::new(HighGuid::Item, 175_000);
    let spawn_catalogs = CreatureSpawnCatalogsLikeCpp::empty_like_cpp();
    execute_server_triggered_spell_like_cpp(
        &mut session,
        &guid_gen,
        &spawn_catalogs,
        SPELL_PERIODIC_HOT as i32,
        ally_guid,
        SpellCastMetadata::default(),
    )
    .await
    .expect("periodic HoT applied to creature");
    let _ = drain_opcodes(&send_rx);
    tick_periodic_auras_like_cpp(&mut session, 1_000, &guid_gen, &spawn_catalogs).await;

    let (ally_hp_after_hot, ally_slot0_present, player_hp_after_hot) = {
        let guard = manager.lock().unwrap();
        let map = guard.find_map(0, 0).unwrap().map();
        let ally = map.get_typed_creature(ally_guid).unwrap();
        let player = map.get_typed_player(player_guid).unwrap();
        (
            ally.current_health(),
            ally.unit()
                .subsystems()
                .auras
                .runtime_application_like_cpp(5)
                .is_some(),
            player.unit().data().health,
        )
    };
    assert_eq!(ally_hp_after_hot, 5_050);
    assert!(
        !ally_slot0_present,
        "depleted runtime heal-absorb slot must be removed"
    );
    assert_eq!(player_hp_after_hot, 5_050);

    let frames2 = drain_opcodes(&send_rx);
    let absorb_logs: Vec<_> = frames2
        .iter()
        .filter(|(op, _)| *op == ServerOpcodes::SpellHealAbsorbLog as u16)
        .map(|(_, raw)| parse_heal_absorb_log(raw))
        .collect();
    assert!(
        absorb_logs.contains(&(
            ally_guid,
            absorb_caster,
            player_guid,
            SPELL_NECROTIC_ABSORB as i32,
            SPELL_PERIODIC_HOT as i32,
            100,
            150
        )),
        "creature periodic HoT absorb log missing: {absorb_logs:?}"
    );
    assert!(
        absorb_logs.contains(&(
            player_guid,
            absorb_caster,
            player_guid,
            SPELL_NECROTIC_ABSORB as i32,
            SPELL_PERIODIC_HOT as i32,
            100,
            150
        )),
        "player periodic HoT absorb log missing: {absorb_logs:?}"
    );
}
