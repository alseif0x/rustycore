// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.232 end-to-end integration tests:
//! 1. Live creature melee Intervene (`SPELL_AURA_INTERCEPT_MELEE_RANGED_ATTACKS = 111`)
//!    redirection (even when the intervening Warrior stands outside the attacker's 5y melee
//!    range, matching C++ `Unit::AttackerStateUpdate` / `GetMeleeHitRedirectTarget`) +
//!    charge consumption + live Thorns (`SPELL_AURA_DAMAGE_SHIELD = 15`) reflection killing
//!    the attacking creature with `SMSG_SPELL_DAMAGE_SHIELD` (`0x2c2e`).
//! 2. Live player melee (`run_player_melee_phase_on_manager_like_cpp`):
//!    - Creature Flame Shield (`15`) reflecting Fire damage onto the attacking player with
//!      `SMSG_SPELL_DAMAGE_SHIELD` (`0x2c2e`), plus `SPELL_AURA_SCHOOL_IMMUNITY` emitting
//!      `SMSG_SPELL_OR_DAMAGE_IMMUNE` (`0x2c2c`) with 0 damage.
//!    - PvP melee Intervene (`111`) redirecting an attacker's swing onto the intervening
//!      Warrior and dropping the charge.
//! 3. Live creature spell casts (`run_creature_spell_phase_on_manager_like_cpp`):
//!    - Grounding Totem (`SPELL_AURA_SPELL_MAGNET = 96`) intercepting hostile Magic casts,
//!      consuming its charge, and being bypassed by `SPELL_ATTR1_NO_REDIRECTION`.
//!    - Intervene (`111`) intercepting hostile Melee/Ranged creature spells.
//! 4. `wow-world-spell` `resolve_magic_or_melee_spell_redirect_on_map_like_cpp` + wire
//!    verification of `SMSG_SPELL_DAMAGE_SHIELD` (`0x2c2e`).

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use wow_constants::{ServerOpcodes, WeaponAttackType};
use wow_core::{ObjectGuid, Position};
use wow_data::spell::{attributes as spell_attrs, aura_types};
use wow_data::{
    SpellDurationEntry, SpellDurationStore, SpellEffectInfo, SpellHitMetadataLikeCpp, SpellInfo,
    SpellMiscStore, SpellStore,
};
use wow_entities::{AppliedAuraRef, OwnedUnitAreaAuraLikeCpp};
use wow_packet::packets::combat::SpellDamageShield;
use wow_packet::{ServerPacket, WorldPacket};
use wow_world::session::{
    AdmittedCreatureExecutionMapLikeCpp, AdmittedCreatureExecutionObjectLikeCpp,
    CreatureAggroConfigLikeCpp, CreatureMeleeTickOutcomeLikeCpp, CreatureSpellTickOutcomeLikeCpp,
    SharedCanonicalMapManager,
};
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistration,
    PlayerRegistry, PlayerSessionRegistrationLikeCpp,
};
use wow_world_core::session::mailbox::{
    DurableCreatureRuntimeCommandsLikeCpp, SharedClientVisibleGuidsLikeCpp,
    SharedClientVisibleTransportsLikeCpp,
};
use wow_world_creature::{
    PlayerMeleeAttackerSnapshotLikeCpp, PlayerMeleePhaseStateLikeCpp,
    PlayerMeleeTickOutcomeLikeCpp, SPELL_ATTR1_NO_REDIRECTION_LIKE_CPP,
    run_creature_melee_phase_on_manager_like_cpp, run_creature_spell_phase_on_manager_like_cpp,
    run_player_melee_phase_on_manager_like_cpp,
};
use wow_world_spell::{
    SpellRedirectKindLikeCpp, TARGET_FLAG_UNIT_ENEMY_LIKE_CPP,
    resolve_magic_or_melee_spell_redirect_on_map_like_cpp,
};
use wow_world_test_support::creature_ai::{
    creature_ai_spell_test_config_like_cpp, creature_ai_test_spell_info_like_cpp,
    spell_misc_entry_like_cpp,
};
use wow_world_test_support::map_objects::{
    add_canonical_test_creature_on_map, add_canonical_test_player_on_map, shared_map_manager,
    test_creature_guid,
};

fn opcode_of(bytes: &[u8]) -> u16 {
    u16::from_le_bytes([bytes[0], bytes[1]])
}

fn register_attacker(registry: &PlayerRegistry, guid: ObjectGuid) -> PlayerRegistration {
    let (send_tx, _rx) = flume::unbounded();
    let (command_tx, _crx) = flume::unbounded();
    let (phase_tx, _prx) = flume::unbounded();
    let reg = PlayerSessionRegistrationLikeCpp {
        identity: PlayerDirectoryIdentityLikeCpp::new("P2232", 1, 0, 1, 1, 0, 2),
        placement: PlayerDirectoryPlacementLikeCpp {
            map_id: 0,
            instance_id: 0,
            position: Position::new(10.0, 10.0, 0.0, 0.0),
            is_in_world: true,
            level: 80,
            is_alive: true,
        },
        active_loot_rolls: Vec::new(),
        realm_send_tx: send_tx.clone(),
        send_tx,
        command_tx,
        session_phase_tx: phase_tx,
        durable_creature_runtime_commands_like_cpp: Arc::new(Mutex::new(
            DurableCreatureRuntimeCommandsLikeCpp::default(),
        )),
        client_visible_guids_like_cpp: SharedClientVisibleGuidsLikeCpp::default(),
        client_visible_transports_like_cpp: SharedClientVisibleTransportsLikeCpp::default(),
        advanced_combat_logging_enabled_like_cpp: Arc::new(AtomicBool::new(false)),
        visibility_refresh_pending_like_cpp: Arc::new(AtomicBool::new(false)),
    };
    registry.register_or_replace(guid, reg, Default::default())
}

fn build_spell_config(
    spell: SpellInfo,
    school_mask: u8,
    defense_type: i8,
    attributes: [u32; 15],
) -> CreatureAggroConfigLikeCpp {
    let spell_id = spell.spell_id;
    let mut config = creature_ai_spell_test_config_like_cpp(spell.clone(), true, 30.0);
    let spell_store = Arc::get_mut(config.spell_store.as_mut().unwrap()).unwrap();
    spell_store.insert_spell_misc_attributes_like_cpp(spell_id, attributes);
    spell_store.insert_spell_hit_metadata_for_difficulty_like_cpp(
        spell_id,
        0,
        SpellHitMetadataLikeCpp {
            category_id: 0,
            charge_category_id: 0,
            defense_type,
            spell_mechanic: 0,
            school_mask,
            effect_mechanics: spell
                .effects()
                .iter()
                .map(|e| (e.effect_index, e.effect_mechanic))
                .collect(),
        },
    );
    let mut misc = spell_misc_entry_like_cpp(232_001, u32::try_from(spell_id).unwrap(), 71);
    misc.attributes = attributes.map(|a| a as i32);
    misc.attributes[0] |= spell_attrs::SPELL_ATTR0_PASSIVE as i32;
    config.spell_misc_store = Some(Arc::new(SpellMiscStore::from_entries([misc])));
    config.spell_duration_store = Some(Arc::new(SpellDurationStore::from_entries([
        SpellDurationEntry {
            id: 10,
            duration: 4_000,
            duration_per_level: 0,
            max_duration: 4_000,
        },
    ])));
    config
}

fn run_creature_melee_tick(
    canonical: &SharedCanonicalMapManager,
    creature_guid: ObjectGuid,
    config: &CreatureAggroConfigLikeCpp,
) -> CreatureMeleeTickOutcomeLikeCpp {
    let mut guard = canonical.lock().unwrap();
    let maps = vec![AdmittedCreatureExecutionMapLikeCpp {
        map_id: 0,
        instance_id: 0,
        incarnation: 0,
    }];
    let selection = vec![AdmittedCreatureExecutionObjectLikeCpp {
        map_id: 0,
        instance_id: 0,
        incarnation: 0,
        creature_guid,
        record_identity: 0,
    }];
    let mut outcome = CreatureMeleeTickOutcomeLikeCpp::default();
    run_creature_melee_phase_on_manager_like_cpp(
        &mut guard,
        &maps,
        &selection,
        config,
        &mut outcome,
    );
    outcome
}

fn run_creature_spell_tick(
    canonical: &SharedCanonicalMapManager,
    creature_guid: ObjectGuid,
    config: &CreatureAggroConfigLikeCpp,
) -> CreatureSpellTickOutcomeLikeCpp {
    let mut guard = canonical.lock().unwrap();
    let maps = vec![AdmittedCreatureExecutionMapLikeCpp {
        map_id: 0,
        instance_id: 0,
        incarnation: 0,
    }];
    let selection = vec![AdmittedCreatureExecutionObjectLikeCpp {
        map_id: 0,
        instance_id: 0,
        incarnation: 0,
        creature_guid,
        record_identity: 0,
    }];
    let mut outcome = CreatureSpellTickOutcomeLikeCpp::default();
    run_creature_spell_phase_on_manager_like_cpp(
        &mut guard,
        &maps,
        &selection,
        config,
        &mut outcome,
    );
    outcome
}

#[test]
fn creature_melee_intervene_redirects_and_thorns_kills_attacker_with_damage_shield_packet() {
    let canonical = shared_map_manager();
    let mob = test_creature_guid(232_101);
    let mage = ObjectGuid::create_player(1, 232_102);
    let warrior = ObjectGuid::create_player(1, 232_103);

    add_canonical_test_creature_on_map(
        &canonical,
        mob,
        1,
        Position::new(0.0, 0.0, 0.0, 0.0),
        0,
        0,
        0,
    );
    add_canonical_test_player_on_map(&canonical, mage, Position::new(1.5, 0.0, 0.0, 0.0), 0, 0);
    // Warrior stands 8 yards behind the mob (outside 5y melee range, inside LOS & Intervene range).
    add_canonical_test_player_on_map(
        &canonical,
        warrior,
        Position::new(-8.0, 0.0, 0.0, 0.0),
        0,
        0,
    );

    let mut store = SpellStore::new();
    let thorns = creature_ai_test_spell_info_like_cpp(467, 6, 0);
    store.insert(467, thorns);
    store.insert_spell_hit_metadata_for_difficulty_like_cpp(
        467,
        0,
        SpellHitMetadataLikeCpp {
            defense_type: 1,
            school_mask: 0x08, // Nature
            ..Default::default()
        },
    );
    let mut thorns_attrs = [0u32; 15];
    thorns_attrs[3] |= spell_attrs::SPELL_ATTR3_ALWAYS_HIT;
    store.insert_spell_misc_attributes_like_cpp(467, thorns_attrs);
    // Guarantee 100% melee hit/expertise on the test mob so the base 5% miss band
    // never flakes the Intervene + Thorns redirection assertions.
    const TEST_HIT_CAP_SPELL: i32 = 999_232;
    let mut hit_cap = creature_ai_test_spell_info_like_cpp(TEST_HIT_CAP_SPELL, 6, 0);
    hit_cap.effects = vec![
        SpellEffectInfo {
            effect_index: 0,
            effect: 6, // SPELL_EFFECT_APPLY_AURA
            effect_aura: aura_types::SPELL_AURA_MOD_HIT_CHANCE,
            effect_base_points: 100,
            ..Default::default()
        },
        SpellEffectInfo {
            effect_index: 1,
            effect: 6, // SPELL_EFFECT_APPLY_AURA
            effect_aura: aura_types::SPELL_AURA_MOD_EXPERTISE,
            effect_base_points: 400,
            ..Default::default()
        },
    ];
    store.insert(TEST_HIT_CAP_SPELL, hit_cap);
    let config = CreatureAggroConfigLikeCpp {
        spell_store: Some(Arc::new(store)),
        ..Default::default()
    };

    {
        let mut guard = canonical.lock().unwrap();
        let map = guard.find_map_mut(0, 0).unwrap().map_mut();
        for (guid, hp) in [(mage, 1_000_u64), (warrior, 1_000_u64)] {
            let pl = map.get_typed_player_mut(guid).unwrap();
            pl.unit_mut().set_level(80);
            pl.unit_mut().set_max_health(hp);
            pl.unit_mut().set_health(hp);
            pl.unit_mut().set_faction(1);
        }
        let mage_auras = &mut map
            .get_typed_player_mut(mage)
            .unwrap()
            .unit_mut()
            .subsystems_mut()
            .auras;
        mage_auras.register_applied_aura_effect_like_cpp(
            AppliedAuraRef::new(3411, warrior, 1, 1),
            aura_types::SPELL_AURA_INTERCEPT_MELEE_RANGED_ATTACKS,
            0,
            0,
        );
        mage_auras.register_applied_aura_effect_like_cpp(
            AppliedAuraRef::new(467, mage, 2, 1),
            aura_types::SPELL_AURA_DAMAGE_SHIELD,
            25,
            0x08,
        );

        let cr = map.get_typed_creature_mut(mob).unwrap();
        cr.unit_mut().set_level(80);
        cr.unit_mut().set_faction(14);
        cr.unit_mut().set_max_health(20);
        cr.unit_mut().set_health(20);
        cr.unit_mut()
            .set_weapon_damage(WeaponAttackType::BaseAttack, 40.0, 40.0);
        cr.unit_mut()
            .set_attack_timer(WeaponAttackType::BaseAttack, 0);
        cr.unit_mut()
            .subsystems_mut()
            .auras
            .register_applied_aura_effect_like_cpp(
                AppliedAuraRef::new(TEST_HIT_CAP_SPELL as u32, mob, 9, 0b11),
                aura_types::SPELL_AURA_MOD_HIT_CHANCE,
                100,
                0,
            );
        cr.enter_combat(mage);
    }

    // Swing 1: Intervene (111) redirects creature swing from mage onto warrior (at -8y) and drops charge.
    let tick1 = run_creature_melee_tick(&canonical, mob, &config);
    assert_eq!(
        tick1.canonical_hits, 1,
        "expected redirected hit to land on warrior: {tick1:?}"
    );
    assert_eq!(tick1.commands.len(), 1);
    assert_eq!(tick1.commands[0].victim_guid, warrior);
    assert!(
        tick1
            .plan
            .events
            .iter()
            .any(|ev| opcode_of(&ev.packet_bytes) == ServerOpcodes::AuraUpdate as u16),
        "expected SMSG_AURA_UPDATE removing consumed Intervene charge"
    );
    {
        let mut guard = canonical.lock().unwrap();
        let map = guard.find_map_mut(0, 0).unwrap().map_mut();
        assert_eq!(
            map.get_typed_player(mage).unwrap().unit().data().health,
            1_000
        );
        assert!(map.get_typed_player(warrior).unwrap().unit().data().health < 1_000);
        assert!(
            !map.get_typed_player(mage)
                .unwrap()
                .unit()
                .subsystems()
                .auras
                .has_aura_type_like_cpp(aura_types::SPELL_AURA_INTERCEPT_MELEE_RANGED_ATTACKS),
            "Intervene charge must be consumed after first swing"
        );
        // Reset mob swing timer for swing 2.
        let cr = map.get_typed_creature_mut(mob).unwrap();
        cr.ai_ownership_mut().swing_timer_ms = 0;
        cr.unit_mut()
            .set_attack_timer(WeaponAttackType::BaseAttack, 0);
    }

    // Swing 2: Mob now hits mage directly; Thorns (15) reflects 25 Nature damage, killing 20 HP mob
    // and emitting SMSG_SPELL_DAMAGE_SHIELD (0x2c2e) with overkill = 5.
    let tick2 = run_creature_melee_tick(&canonical, mob, &config);
    assert_eq!(tick2.canonical_hits, 1);
    assert_eq!(tick2.commands.len(), 1);
    assert_eq!(tick2.commands[0].victim_guid, mage);
    let shield_event = tick2
        .plan
        .events
        .iter()
        .find(|ev| opcode_of(&ev.packet_bytes) == ServerOpcodes::SpellDamageShield as u16)
        .expect("expected SMSG_SPELL_DAMAGE_SHIELD (0x2c2e)");
    let mut pkt = WorldPacket::from_bytes(&shield_event.packet_bytes[2..]);
    let decoded_attacker = pkt.read_packed_guid().unwrap();
    let decoded_defender = pkt.read_packed_guid().unwrap();
    let decoded_spell_id = pkt.read_int32().unwrap();
    let decoded_total_damage = pkt.read_int32().unwrap();
    let decoded_original_damage = pkt.read_int32().unwrap();
    let decoded_overkill = pkt.read_int32().unwrap();
    let decoded_school_mask = pkt.read_int32().unwrap();
    let decoded_absorbed = pkt.read_int32().unwrap();
    assert_eq!(decoded_attacker, mage);
    assert_eq!(decoded_defender, mob);
    assert_eq!(decoded_spell_id, 467);
    assert_eq!(decoded_total_damage, 25);
    assert_eq!(decoded_original_damage, 25);
    assert_eq!(decoded_overkill, 5);
    assert_eq!(decoded_school_mask, 0x08);
    assert_eq!(decoded_absorbed, 0);

    let guard = canonical.lock().unwrap();
    let mob_after = guard
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_creature(mob)
        .unwrap();
    assert!(
        !mob_after.is_alive(),
        "Thorns reflection should kill 20 HP mob"
    );
    assert_eq!(mob_after.unit().data().health, 0);
}

#[test]
fn player_melee_reflects_creature_damage_shield_respects_immunity_and_redirects_intervene() {
    let canonical = shared_map_manager();
    let registry = PlayerRegistry::new();
    let rogue = ObjectGuid::create_player(1, 232_201);
    let mage = ObjectGuid::create_player(1, 232_202);
    let warrior = ObjectGuid::create_player(1, 232_203);
    let flame_mob = test_creature_guid(232_204);

    add_canonical_test_player_on_map(&canonical, rogue, Position::new(0.0, 0.0, 0.0, 0.0), 0, 0);
    add_canonical_test_creature_on_map(
        &canonical,
        flame_mob,
        1,
        Position::new(1.5, 0.0, 0.0, 0.0),
        0,
        0,
        0,
    );
    add_canonical_test_player_on_map(&canonical, mage, Position::new(1.5, 0.5, 0.0, 0.0), 0, 0);
    add_canonical_test_player_on_map(
        &canonical,
        warrior,
        Position::new(-7.0, 0.0, 0.0, 0.0),
        0,
        0,
    );

    let mut store = SpellStore::new();
    let flame_shield = creature_ai_test_spell_info_like_cpp(14916, 6, 0);
    store.insert(14916, flame_shield);
    store.insert_spell_hit_metadata_for_difficulty_like_cpp(
        14916,
        0,
        SpellHitMetadataLikeCpp {
            defense_type: 1,
            school_mask: 0x04, // Fire
            ..Default::default()
        },
    );
    let mut fs_attrs = [0u32; 15];
    fs_attrs[3] |= spell_attrs::SPELL_ATTR3_ALWAYS_HIT;
    store.insert_spell_misc_attributes_like_cpp(14916, fs_attrs);
    let config = CreatureAggroConfigLikeCpp {
        spell_store: Some(Arc::new(store)),
        ..Default::default()
    };

    {
        let mut guard = canonical.lock().unwrap();
        let map = guard.find_map_mut(0, 0).unwrap().map_mut();
        for guid in [rogue, mage, warrior] {
            let pl = map.get_typed_player_mut(guid).unwrap();
            pl.unit_mut().set_level(80);
            pl.unit_mut().set_max_health(500);
            pl.unit_mut().set_health(500);
            pl.unit_mut()
                .set_weapon_damage(WeaponAttackType::BaseAttack, 30.0, 30.0);
        }
        map.get_typed_player_mut(rogue)
            .unwrap()
            .unit_mut()
            .set_faction(1);
        map.get_typed_player_mut(mage)
            .unwrap()
            .unit_mut()
            .set_faction(2);
        map.get_typed_player_mut(warrior)
            .unwrap()
            .unit_mut()
            .set_faction(2);
        {
            let r = map.get_typed_player_mut(rogue).unwrap();
            let mut stats = *r.effective_combat_stats_like_cpp();
            stats.melee_hit_chance_pct = 100.0;
            stats.mainhand_expertise = 400.0;
            r.replace_effective_combat_stats_like_cpp(stats);
            let _ = r.unit_mut().attack_like_cpp(flame_mob, true, true, true);
            r.unit_mut()
                .set_attack_timer(WeaponAttackType::BaseAttack, 0);
        }
        let mob = map.get_typed_creature_mut(flame_mob).unwrap();
        mob.unit_mut().set_level(80);
        mob.unit_mut().set_faction(14);
        mob.unit_mut().set_max_health(1_000);
        mob.unit_mut().set_health(1_000);
        mob.unit_mut()
            .subsystems_mut()
            .auras
            .register_applied_aura_effect_like_cpp(
                AppliedAuraRef::new(14916, flame_mob, 0, 1),
                aura_types::SPELL_AURA_DAMAGE_SHIELD,
                30,
                0x04,
            );
    }

    let attacker_snap = vec![PlayerMeleeAttackerSnapshotLikeCpp {
        registration: register_attacker(&registry, rogue),
        player_guid: rogue,
        map_id: 0,
        instance_id: 0,
        in_combat_mirror: true,
        tap_group_guids: Vec::new(),
    }];
    let mut phase_state = PlayerMeleePhaseStateLikeCpp::default();

    // 1. Rogue hits Flame Shield mob -> 30 Fire reflected onto rogue + SMSG_SPELL_DAMAGE_SHIELD.
    let mut out1 = PlayerMeleeTickOutcomeLikeCpp::default();
    {
        let mut guard = canonical.lock().unwrap();
        run_player_melee_phase_on_manager_like_cpp(
            &mut guard,
            &attacker_snap,
            100,
            &mut phase_state,
            &config,
            &mut out1,
        );
    }
    assert_eq!(out1.creature_hits, 1);
    assert!(
        out1.plan
            .events
            .iter()
            .any(|ev| opcode_of(&ev.packet_bytes) == ServerOpcodes::SpellDamageShield as u16),
        "expected SMSG_SPELL_DAMAGE_SHIELD from creature Flame Shield"
    );
    let rogue_hp_after_1 = canonical
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_player(rogue)
        .unwrap()
        .unit()
        .data()
        .health;
    assert_eq!(rogue_hp_after_1, 470);

    // 2. Grant Fire school immunity -> Flame Shield deals 0 damage and emits SMSG_SPELL_OR_DAMAGE_IMMUNE.
    {
        let mut guard = canonical.lock().unwrap();
        let map = guard.find_map_mut(0, 0).unwrap().map_mut();
        let r = map.get_typed_player_mut(rogue).unwrap();
        r.unit_mut()
            .set_attack_timer(WeaponAttackType::BaseAttack, 0);
        r.unit_mut()
            .subsystems_mut()
            .auras
            .register_applied_aura_effect_like_cpp(
                AppliedAuraRef::new(45438, rogue, 5, 1),
                aura_types::SPELL_AURA_SCHOOL_IMMUNITY,
                0,
                0x04,
            );
    }
    let mut out2 = PlayerMeleeTickOutcomeLikeCpp::default();
    {
        let mut guard = canonical.lock().unwrap();
        run_player_melee_phase_on_manager_like_cpp(
            &mut guard,
            &attacker_snap,
            100,
            &mut phase_state,
            &config,
            &mut out2,
        );
    }
    assert_eq!(out2.creature_hits, 1);
    assert!(
        out2.plan
            .events
            .iter()
            .any(|ev| opcode_of(&ev.packet_bytes) == ServerOpcodes::SpellOrDamageImmune as u16),
        "expected SMSG_SPELL_OR_DAMAGE_IMMUNE when attacker is Fire-immune"
    );
    assert!(
        !out2
            .plan
            .events
            .iter()
            .any(|ev| opcode_of(&ev.packet_bytes) == ServerOpcodes::SpellDamageShield as u16)
    );

    // 3. Rogue switches to mage guarded by warrior's Intervene (111) -> swing lands on warrior instead of mage.
    {
        let mut guard = canonical.lock().unwrap();
        let map = guard.find_map_mut(0, 0).unwrap().map_mut();
        map.get_typed_player_mut(mage)
            .unwrap()
            .unit_mut()
            .subsystems_mut()
            .auras
            .register_applied_aura_effect_like_cpp(
                AppliedAuraRef::new(3411, warrior, 3, 1),
                aura_types::SPELL_AURA_INTERCEPT_MELEE_RANGED_ATTACKS,
                0,
                0,
            );
        let r = map.get_typed_player_mut(rogue).unwrap();
        let _ = r.unit_mut().attack_like_cpp(mage, true, true, true);
        r.unit_mut()
            .set_attack_timer(WeaponAttackType::BaseAttack, 0);
    }
    let mut out3 = PlayerMeleeTickOutcomeLikeCpp::default();
    {
        let mut guard = canonical.lock().unwrap();
        run_player_melee_phase_on_manager_like_cpp(
            &mut guard,
            &attacker_snap,
            100,
            &mut phase_state,
            &config,
            &mut out3,
        );
    }
    assert_eq!(out3.player_hits, 1);
    assert_eq!(out3.commands[0].victim_guid, Some(warrior));
    let guard = canonical.lock().unwrap();
    let map = guard.find_map(0, 0).unwrap().map();
    assert_eq!(
        map.get_typed_player(mage).unwrap().unit().data().health,
        500
    );
    assert!(map.get_typed_player(warrior).unwrap().unit().data().health < 500);
}

#[test]
fn creature_spell_redirects_to_grounding_totem_respects_no_redirection_and_intervene() {
    let canonical = shared_map_manager();
    let mob = test_creature_guid(232_301);
    let shaman = ObjectGuid::create_player(1, 232_302);
    let totem = test_creature_guid(232_303);
    let warrior = ObjectGuid::create_player(1, 232_304);

    add_canonical_test_creature_on_map(
        &canonical,
        mob,
        1,
        Position::new(0.0, 0.0, 0.0, 0.0),
        0,
        0,
        0,
    );
    add_canonical_test_player_on_map(&canonical, shaman, Position::new(10.0, 0.0, 0.0, 0.0), 0, 0);
    add_canonical_test_creature_on_map(
        &canonical,
        totem,
        5925,
        Position::new(9.0, 1.0, 0.0, 0.0),
        0,
        0,
        0,
    );
    add_canonical_test_player_on_map(
        &canonical,
        warrior,
        Position::new(8.0, -1.0, 0.0, 0.0),
        0,
        0,
    );

    let bolt_id = 77_232_i32;
    let mut bolt = creature_ai_test_spell_info_like_cpp(bolt_id, 6, 0);
    bolt.effect_base_points = 50;
    bolt.effects[0].effect_base_points = 50;
    let mut attrs = [0u32; 15];
    attrs[3] |= spell_attrs::SPELL_ATTR3_ALWAYS_HIT;
    attrs[7] |= 0x0200_0000; // SPELL_ATTR7_NO_ATTACK_MISS
    let config_magic = build_spell_config(bolt.clone(), 0x04, 1, attrs);

    {
        let mut guard = canonical.lock().unwrap();
        let map = guard.find_map_mut(0, 0).unwrap().map_mut();
        for guid in [shaman, warrior] {
            let pl = map.get_typed_player_mut(guid).unwrap();
            pl.unit_mut().set_level(80);
            pl.unit_mut().set_max_health(500);
            pl.unit_mut().set_health(500);
            pl.unit_mut().set_faction(1);
            pl.unit_mut()
                .subsystems_mut()
                .auras
                .set_spell_hit_aura_authority_inert_like_cpp(true);
        }
        let tot = map.get_typed_creature_mut(totem).unwrap();
        tot.unit_mut().set_level(80);
        tot.unit_mut().set_faction(1);
        tot.unit_mut().set_max_health(200);
        tot.unit_mut().set_health(200);
        tot.unit_mut().set_summoned_by_like_cpp(shaman);
        tot.unit_mut()
            .subsystems_mut()
            .auras
            .set_spell_hit_aura_authority_inert_like_cpp(true);

        map.get_typed_player_mut(shaman)
            .unwrap()
            .unit_mut()
            .subsystems_mut()
            .auras
            .register_applied_aura_effect_like_cpp(
                AppliedAuraRef::new(8178, totem, 1, 1),
                aura_types::SPELL_AURA_SPELL_MAGNET,
                0,
                0,
            );

        let cr = map.get_typed_creature_mut(mob).unwrap();
        cr.set_ai_identity_names_runtime_like_cpp("CombatAI", String::new());
        cr.set_spell(0, bolt_id as u32);
        cr.unit_mut().set_level(80);
        cr.unit_mut().set_faction(14);
        cr.unit_mut()
            .subsystems_mut()
            .auras
            .set_spell_hit_aura_authority_inert_like_cpp(true);
        cr.unit_mut()
            .subsystems_mut()
            .auras
            .set_spell_cast_log_aura_authority_inert_like_cpp(true);
        cr.enter_combat(shaman);
    }

    // 1. Magic creature cast redirects to Grounding Totem (96), damaging totem and leaving shaman untouched.
    let out_ground = run_creature_spell_tick(&canonical, mob, &config_magic);
    assert_eq!(out_ground.spell_hits, 1, "{out_ground:?}");
    {
        let mut guard = canonical.lock().unwrap();
        let map = guard.find_map_mut(0, 0).unwrap().map_mut();
        assert_eq!(
            map.get_typed_player(shaman).unwrap().unit().data().health,
            500
        );
        assert!(map.get_typed_creature(totem).unwrap().unit().data().health < 200);
        // Re-apply Grounding Totem aura and test SPELL_ATTR1_NO_REDIRECTION bypass.
        map.get_typed_player_mut(shaman)
            .unwrap()
            .unit_mut()
            .subsystems_mut()
            .auras
            .register_applied_aura_effect_like_cpp(
                AppliedAuraRef::new(8178, totem, 1, 1),
                aura_types::SPELL_AURA_SPELL_MAGNET,
                0,
                0,
            );
        let mob_mut = map.get_typed_creature_mut(mob).unwrap();
        mob_mut.reset_creature_spell_schedule_like_cpp();
        mob_mut
            .unit_mut()
            .subsystems_mut()
            .spells
            .history
            .reset_all_cooldowns();
    }

    let mut no_redir_attrs = attrs;
    no_redir_attrs[1] |= SPELL_ATTR1_NO_REDIRECTION_LIKE_CPP;
    let config_no_redir = build_spell_config(bolt.clone(), 0x04, 1, no_redir_attrs);
    let out_bypass = run_creature_spell_tick(&canonical, mob, &config_no_redir);
    assert_eq!(out_bypass.spell_hits, 1);
    {
        let mut guard = canonical.lock().unwrap();
        let map = guard.find_map_mut(0, 0).unwrap().map_mut();
        assert!(
            map.get_typed_player(shaman).unwrap().unit().data().health < 500,
            "SPELL_ATTR1_NO_REDIRECTION must bypass Grounding Totem"
        );
        // Apply Intervene (111) from warrior onto shaman and cast Melee creature ability (defense_type=2).
        map.get_typed_player_mut(shaman)
            .unwrap()
            .unit_mut()
            .subsystems_mut()
            .auras
            .register_applied_aura_effect_like_cpp(
                AppliedAuraRef::new(3411, warrior, 2, 1),
                aura_types::SPELL_AURA_INTERCEPT_MELEE_RANGED_ATTACKS,
                0,
                0,
            );
        let mob_mut = map.get_typed_creature_mut(mob).unwrap();
        mob_mut.reset_creature_spell_schedule_like_cpp();
        mob_mut
            .unit_mut()
            .subsystems_mut()
            .spells
            .history
            .reset_all_cooldowns();
    }

    let config_melee_spell = build_spell_config(bolt, 0x01, 2, attrs);
    let out_intervene = run_creature_spell_tick(&canonical, mob, &config_melee_spell);
    assert_eq!(out_intervene.spell_hits, 1);
    let guard = canonical.lock().unwrap();
    let map = guard.find_map(0, 0).unwrap().map();
    assert!(
        map.get_typed_player(warrior).unwrap().unit().data().health < 500,
        "Intervene (111) must redirect hostile melee/ranged creature spell onto warrior"
    );
}

#[test]
fn spell_redirect_engine_and_damage_shield_packet_metadata_parity_like_cpp() {
    let canonical = shared_map_manager();
    let caster = ObjectGuid::create_player(1, 232_401);
    let shaman = ObjectGuid::create_player(1, 232_402);
    let party_ally = ObjectGuid::create_player(1, 232_403);
    let totem = test_creature_guid(232_404);

    add_canonical_test_player_on_map(&canonical, caster, Position::new(0.0, 0.0, 0.0, 0.0), 0, 0);
    add_canonical_test_player_on_map(&canonical, shaman, Position::new(10.0, 0.0, 0.0, 0.0), 0, 0);
    add_canonical_test_player_on_map(
        &canonical,
        party_ally,
        Position::new(11.0, 0.0, 0.0, 0.0),
        0,
        0,
    );
    add_canonical_test_creature_on_map(
        &canonical,
        totem,
        5925,
        Position::new(9.0, 0.0, 0.0, 0.0),
        0,
        0,
        0,
    );

    let mut guard = canonical.lock().unwrap();
    let map = guard.find_map_mut(0, 0).unwrap().map_mut();
    map.get_typed_player_mut(caster)
        .unwrap()
        .unit_mut()
        .set_faction(1);
    map.get_typed_player_mut(shaman)
        .unwrap()
        .unit_mut()
        .set_faction(2);
    map.get_typed_player_mut(party_ally)
        .unwrap()
        .unit_mut()
        .set_faction(2);
    {
        let tot = map.get_typed_creature_mut(totem).unwrap();
        tot.unit_mut().set_faction(2);
        tot.unit_mut().set_summoned_by_like_cpp(shaman);
        tot.unit_mut()
            .subsystems_mut()
            .auras
            .register_owned_unit_area_aura_like_cpp(OwnedUnitAreaAuraLikeCpp {
                spell_id: 8178,
                difficulty_id: 0,
                caster_guid: totem,
                cast_id: ObjectGuid::EMPTY,
                spell_visual_id: 0,
                duration_ms: 45_000,
                remaining_ms: Some(45_000),
                update_target_map_timer_ms: 500,
                disable_while_dead: true,
                death_persistent: false,
                effects: Vec::new(),
                applied_targets: vec![(shaman, 1), (party_ally, 1)],
            });
    }
    for g in [shaman, party_ally] {
        map.get_typed_player_mut(g)
            .unwrap()
            .unit_mut()
            .subsystems_mut()
            .auras
            .register_applied_aura_type_like_cpp(
                AppliedAuraRef::new(8178, totem, 4, 1),
                aura_types::SPELL_AURA_SPELL_MAGNET,
            );
    }

    let outcome = resolve_magic_or_melee_spell_redirect_on_map_like_cpp(
        map,
        caster,
        shaman,
        1,
        TARGET_FLAG_UNIT_ENEMY_LIKE_CPP,
        &[0; 15],
        None,
        None,
        None,
        |_, _, _| true,
    )
    .expect("Grounding Totem must redirect hostile player Magic spell");
    assert_eq!(outcome.kind, SpellRedirectKindLikeCpp::MagicSpellMagnet);
    assert_eq!(outcome.redirected_target_guid, totem);
    assert!(outcome.aura_removed);
    assert_eq!(
        outcome.aura_updates.len(),
        2,
        "must strip Grounding Totem aura from both shaman and party ally"
    );

    assert_eq!(SpellDamageShield::OPCODE, ServerOpcodes::SpellDamageShield);
}
