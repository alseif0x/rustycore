// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Unit tests for all `22` pet `AuraScript` registrations ported from
//! TrinityCore 3.4.3 `src/server/scripts/Spells/spell_pet.cpp`.

use std::collections::HashSet;

use wow_core::ObjectGuid;
use wow_core::guid::HighGuid;
use wow_data::SpellScriptNamesStoreLikeCpp;

use crate::spell_scripts::pet::{self, PetOwnerStatsLikeCpp};
use crate::spell_scripts::{
    AuraHookKindLikeCpp as Ah, AuraScriptCtxLikeCpp, ScriptActionLikeCpp,
    SpellScriptRegistryLikeCpp, UnitScriptSnapshotLikeCpp,
    cleanup_all_aura_states_for_unit_like_cpp, dispatch_aura_hook_with_registry_like_cpp,
    get_aura_script_state_like_cpp, with_aura_script_state_mut_like_cpp,
};

struct PetHarness {
    reg: SpellScriptRegistryLikeCpp,
    store: SpellScriptNamesStoreLikeCpp,
}

impl PetHarness {
    fn new(pairs: impl IntoIterator<Item = (u32, &'static str)>) -> Self {
        let mut reg = SpellScriptRegistryLikeCpp::new();
        pet::register(&mut reg);
        Self {
            reg,
            store: SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp(pairs),
        }
    }

    fn run(&self, hook: Ah, ctx: &mut AuraScriptCtxLikeCpp) {
        dispatch_aura_hook_with_registry_like_cpp(&self.reg, Some(&self.store), hook, ctx);
    }

    fn calc(
        &self,
        spell_id: u32,
        eff: u8,
        pet: &UnitScriptSnapshotLikeCpp,
        owner: Option<&UnitScriptSnapshotLikeCpp>,
        initial: i32,
    ) -> i32 {
        let mut ctx = AuraScriptCtxLikeCpp::new(spell_id, eff, pet.guid, pet.clone());
        ctx.target = owner.cloned();
        ctx.amount = initial;
        self.run(Ah::DoEffectCalcAmount, &mut ctx);
        ctx.amount
    }
}

fn player_snap(low: i64) -> UnitScriptSnapshotLikeCpp {
    let mut snap =
        UnitScriptSnapshotLikeCpp::minimal_like_cpp(ObjectGuid::create_player(1, low), 0);
    snap.is_player = true;
    snap.health = 25_000;
    snap.max_health = 25_000;
    snap
}

fn pet_snap(entry: u32, counter: i64, health: u64, max_health: u64) -> UnitScriptSnapshotLikeCpp {
    let guid = ObjectGuid::create_world_object(HighGuid::Pet, 0, 1, 0, 0, entry, counter);
    let mut snap = UnitScriptSnapshotLikeCpp::minimal_like_cpp(guid, 0);
    snap.entry = entry;
    snap.is_creature = true;
    snap.health = health;
    snap.max_health = max_health;
    snap.max_power = 4_000;
    snap
}

fn guardian_snap(
    entry: u32,
    counter: i64,
    health: u64,
    max_health: u64,
) -> UnitScriptSnapshotLikeCpp {
    let guid = ObjectGuid::create_creature_like_cpp(1, 0, entry, counter);
    let mut snap = UnitScriptSnapshotLikeCpp::minimal_like_cpp(guid, 0);
    snap.entry = entry;
    snap.is_creature = true;
    snap.health = health;
    snap.max_health = max_health;
    snap
}

#[test]
fn pet_registers_all_22_exact_script_names_as_aura_scripts() {
    let mut reg = SpellScriptRegistryLikeCpp::new();
    pet::register(&mut reg);
    assert_eq!(pet::SCRIPT_NAMES.len(), 22);
    assert_eq!(reg.len(), 22);

    let mut seen = HashSet::new();
    for &name in pet::SCRIPT_NAMES {
        assert!(seen.insert(name), "duplicate pet ScriptName: {name}");
        let (_, binding) = reg
            .get(name)
            .unwrap_or_else(|| panic!("missing pet ScriptName: {name}"));
        assert!(binding.has_aura(), "{name} must have an AuraScript handler");
        assert!(
            !binding.has_spell(),
            "{name} must be AuraScript-only as in spell_pet.cpp"
        );
        assert!(
            binding.handles_aura_hook(Ah::DoEffectCalcAmount),
            "{name} must handle DoEffectCalcAmount"
        );
    }

    for lifecycle_name in [
        "spell_warl_pet_scaling_01",
        "spell_warl_pet_scaling_02",
        "spell_hun_pet_scaling_01",
        "spell_dk_pet_scaling_01",
    ] {
        let (_, binding) = reg
            .get(lifecycle_name)
            .expect("lifecycle script registered");
        assert!(binding.handles_aura_hook(Ah::AfterEffectApply));
        assert!(binding.handles_aura_hook(Ah::OnEffectRemove));
    }
}

#[test]
fn gen_pet_calculate_handles_all_spell_branches_and_load_gate() {
    let env = PetHarness::new([
        (19_591, "spell_gen_pet_calculate"),
        (35_695, "spell_gen_pet_calculate"),
        (61_013, "spell_gen_pet_calculate"),
        (61_017, "spell_gen_pet_calculate"),
        (61_697, "spell_gen_pet_calculate"),
        (99_999, "spell_gen_pet_calculate"),
    ]);
    let owner = player_snap(901);
    let pet = pet_snap(17_252, 901, 10_000, 10_000);
    pet::set_pet_owner_stats(
        owner.guid,
        &PetOwnerStatsLikeCpp {
            mod_spell_crit_chance: 3.0,
            mod_weapon_crit_pct: 4.0,
            mod_crit_pct: 2.0,
            rating_crit_spell: 6.5,
            rating_crit_melee: 7.5,
            mod_hit_chance: 3.0,
            rating_hit_melee: 5.5,
            mod_spell_hit_chance: 4.0,
            rating_hit_spell: 6.2,
            mod_expertise: 5.0,
            rating_expertise: 7.8,
            ..PetOwnerStatsLikeCpp::default()
        },
    );

    // 19591: EF0 melee crit = 18; EF1 spell crit = 16. 35695 swaps EF0/EF1.
    assert_eq!(env.calc(19_591, 0, &pet, Some(&owner), 1), 19);
    assert_eq!(env.calc(19_591, 1, &pet, Some(&owner), 2), 18);
    assert_eq!(env.calc(35_695, 0, &pet, Some(&owner), 0), 16);
    assert_eq!(env.calc(35_695, 1, &pet, Some(&owner), 0), 18);

    // 61013 / 61017: melee hit = 8, spell hit = 10, expertise = 12.
    for sid in [61_013, 61_017] {
        assert_eq!(env.calc(sid, 0, &pet, Some(&owner), 0), 8);
        assert_eq!(env.calc(sid, 1, &pet, Some(&owner), 0), 10);
        assert_eq!(env.calc(sid, 2, &pet, Some(&owner), 0), 12);
    }

    // 61697: melee hit = 8, spell hit = 10, EF2 untouched; unknown ID untouched.
    assert_eq!(env.calc(61_697, 0, &pet, Some(&owner), 0), 8);
    assert_eq!(env.calc(61_697, 1, &pet, Some(&owner), 0), 10);
    assert_eq!(env.calc(61_697, 2, &pet, Some(&owner), 7), 7);
    assert_eq!(env.calc(99_999, 0, &pet, Some(&owner), 5), 5);

    // Non-player or missing owner fails Load().
    let npc = guardian_snap(1_234, 901, 5_000, 5_000);
    assert_eq!(env.calc(19_591, 0, &pet, Some(&npc), 5), 5);
    assert_eq!(env.calc(19_591, 0, &pet, None, 5), 5);
    cleanup_all_aura_states_for_unit_like_cpp(owner.guid);
}

#[test]
fn warlock_pet_scaling_01_and_02_cover_stats_glyph_and_lifecycle() {
    let env = PetHarness::new([
        (34_947, "spell_warl_pet_scaling_01"),
        (34_956, "spell_warl_pet_scaling_02"),
    ]);
    let mut owner = player_snap(902);
    owner.active_aura_spell_ids.push(56_246);
    let felguard = pet_snap(17_252, 902, 8_000, 8_000);
    let imp = pet_snap(416, 902, 5_000, 5_000);
    let non_pet = guardian_snap(17_252, 902, 8_000, 8_000);

    pet::set_pet_owner_stats(
        owner.guid,
        &PetOwnerStatsLikeCpp {
            stamina: 400,
            intellect: 300,
            armor: 2_000,
            res_fire: 100,
            fire_damage_done: 800,
            shadow_damage_done: 1_000,
            pet_base_health: 2_000,
            pet_base_mana: 1_500,
            pet_base_attack_power: 430.0,
            ..PetOwnerStatsLikeCpp::default()
        },
    );

    assert_eq!(env.calc(34_947, 0, &felguard, Some(&owner), 0), 300);
    assert_eq!(env.calc(34_947, 1, &felguard, Some(&owner), 0), 770);
    assert_eq!(env.calc(34_947, 1, &imp, Some(&owner), 0), 570);
    assert_eq!(env.calc(34_947, 2, &felguard, Some(&owner), 0), 150);
    assert_eq!(env.calc(34_947, 0, &non_pet, Some(&owner), 5), 5);

    assert_eq!(pet::warlock_pet_health_mod(416, 100), 839);
    assert_eq!(pet::warlock_pet_health_mod(17_252, 100), 1_100);
    assert_eq!(pet::warlock_pet_health_mod(1_860, 100), 1_100);
    assert_eq!(pet::warlock_pet_health_mod(1_863, 100), 910);
    assert_eq!(pet::warlock_pet_health_mod(417, 100), 950);
    assert_eq!(pet::warlock_pet_health_mod(99_999, 100), 0);

    with_aura_script_state_mut_like_cpp(felguard.guid, 34_947, felguard.guid, |st| {
        st.i32_slots[0] = 100;
    });
    let mut s1 = AuraScriptCtxLikeCpp::new(34_947, 0, felguard.guid, felguard.clone());
    s1.target = Some(owner.clone());
    env.run(Ah::AfterEffectApply, &mut s1);
    let st1 = get_aura_script_state_like_cpp(felguard.guid, 34_947, felguard.guid).unwrap();
    assert_eq!(st1.i32_slots[1], 3_100);
    env.run(Ah::OnEffectRemove, &mut s1);
    let st1_r = get_aura_script_state_like_cpp(felguard.guid, 34_947, felguard.guid).unwrap();
    assert_eq!(st1_r.i32_slots[1], 2_000);

    assert_eq!(env.calc(34_956, 0, &felguard, Some(&owner), 0), 90);
    assert_eq!(env.calc(34_956, 1, &felguard, Some(&owner), 0), 700);
    assert_eq!(env.calc(34_956, 2, &felguard, Some(&owner), 0), 40);
    assert_eq!(pet::warlock_pet_mana_mod(416, 100), 490);
    assert_eq!(pet::warlock_pet_mana_mod(17_252, 90), 1_035);
    let mut s2 = AuraScriptCtxLikeCpp::new(34_956, 0, felguard.guid, felguard.clone());
    s2.target = Some(owner.clone());
    env.run(Ah::AfterEffectApply, &mut s2);
    let st2 = get_aura_script_state_like_cpp(felguard.guid, 34_956, felguard.guid).unwrap();
    assert_eq!(st2.i32_slots[1], 2_535);
    env.run(Ah::OnEffectRemove, &mut s2);
    let st2_r = get_aura_script_state_like_cpp(felguard.guid, 34_956, felguard.guid).unwrap();
    assert_eq!(st2_r.i32_slots[1], 1_500);

    // Negative school damage clamps to 0; unseeded snapshot falls back to owner.spell_power.
    pet::set_pet_owner_stats(
        owner.guid,
        &PetOwnerStatsLikeCpp {
            fire_damage_done: -50,
            shadow_damage_done: -20,
            ..PetOwnerStatsLikeCpp::default()
        },
    );
    assert_eq!(env.calc(34_947, 1, &imp, Some(&owner), 0), 0);
    assert_eq!(env.calc(34_947, 2, &imp, Some(&owner), 0), 0);
    cleanup_all_aura_states_for_unit_like_cpp(owner.guid);
    owner.spell_power = 1_000;
    assert_eq!(env.calc(34_947, 1, &imp, Some(&owner), 0), 570);
    cleanup_all_aura_states_for_unit_like_cpp(felguard.guid);
}

#[test]
fn warlock_scaling_03_to_05_passives_and_shaman_scaling_04() {
    let env = PetHarness::new([
        (34_957, "spell_warl_pet_scaling_03"),
        (34_958, "spell_warl_pet_scaling_04"),
        (61_013, "spell_warl_pet_scaling_05"),
        (35_695, "spell_warl_pet_passive"),
        (35_697, "spell_warl_pet_passive_damage_done"),
        (18_735, "spell_warl_pet_passive_voidwalker"),
        (61_783, "spell_sha_pet_scaling_04"),
    ]);
    let mut owner = player_snap(903);
    pet::set_pet_owner_stats(
        owner.guid,
        &PetOwnerStatsLikeCpp {
            res_frost: 150,
            res_arcane: 200,
            res_nature: 250,
            res_shadow: 300,
            mod_spell_crit_chance: 10.0,
            mod_weapon_crit_pct: 15.0,
            mod_crit_pct: 5.0,
            rating_crit_spell: 10.0,
            rating_crit_melee: 15.0,
            mod_hit_chance: 2.0,
            rating_hit_melee: 4.5,
            mod_spell_hit_chance: 3.0,
            rating_hit_spell: 8.5,
            mod_expertise: 99.0,
            ..PetOwnerStatsLikeCpp::default()
        },
    );
    let vw = pet_snap(1_860, 903, 9_000, 9_000);
    let felhunter = pet_snap(417, 903, 7_000, 7_000);
    let succubus = pet_snap(1_863, 903, 7_000, 7_000);
    let felguard = pet_snap(17_252, 903, 9_000, 9_000);
    let imp = pet_snap(416, 903, 5_000, 5_000);

    assert_eq!(env.calc(34_957, 0, &vw, Some(&owner), 0), 60);
    assert_eq!(env.calc(34_957, 1, &vw, Some(&owner), 0), 80);
    assert_eq!(env.calc(34_957, 2, &vw, Some(&owner), 0), 100);
    assert_eq!(env.calc(34_958, 0, &vw, Some(&owner), 0), 120);
    for eff in 0..=2 {
        assert_eq!(env.calc(61_013, eff, &vw, Some(&owner), 0), 11);
    }

    // Improved Demonic Tactics: none -> R1 (10%) -> R3 (30%).
    assert_eq!(env.calc(35_695, 0, &vw, Some(&owner), 5), 5);
    owner.active_aura_spell_ids.push(54_347);
    assert_eq!(env.calc(35_695, 0, &vw, Some(&owner), 0), 3);
    assert_eq!(env.calc(35_695, 1, &vw, Some(&owner), 0), 4);
    owner.active_aura_spell_ids.push(54_349);
    assert_eq!(env.calc(35_695, 0, &vw, Some(&owner), 0), 9);
    assert_eq!(env.calc(35_695, 1, &vw, Some(&owner), 0), 12);

    for eff in 0..=1 {
        assert_eq!(env.calc(35_697, eff, &vw, Some(&owner), 100), 84);
        assert_eq!(env.calc(35_697, eff, &felhunter, Some(&owner), 100), 80);
        assert_eq!(env.calc(35_697, eff, &succubus, Some(&owner), 100), 105);
        assert_eq!(env.calc(35_697, eff, &felguard, Some(&owner), 100), 105);
        assert_eq!(env.calc(35_697, eff, &imp, Some(&owner), 100), 100);
    }

    assert_eq!(env.calc(18_735, 0, &vw, Some(&owner), 10), 10);
    owner.active_aura_spell_ids.push(56_247);
    assert_eq!(env.calc(18_735, 0, &vw, Some(&owner), 10), 30);

    let wolf = guardian_snap(29_264, 903, 6_000, 6_000);
    assert_eq!(env.calc(61_783, 0, &wolf, Some(&owner), 0), 6);
    assert_eq!(env.calc(61_783, 1, &wolf, Some(&owner), 0), 11);
    cleanup_all_aura_states_for_unit_like_cpp(owner.guid);
}

#[test]
fn hunter_pet_scaling_01_wild_hunt_and_health_preservation() {
    let env = PetHarness::new([(34_902, "spell_hun_pet_scaling_01")]);
    let owner = player_snap(904);
    pet::set_pet_owner_stats(
        owner.guid,
        &PetOwnerStatsLikeCpp {
            stamina: 1_000,
            ranged_attack_power: 1_000,
            ..PetOwnerStatsLikeCpp::default()
        },
    );
    let mut pet = pet_snap(1_132, 904, 5_500, 10_000);

    assert_eq!(env.calc(34_902, 0, &pet, Some(&owner), 0), 450);
    assert_eq!(env.calc(34_902, 1, &pet, Some(&owner), 0), 220);
    assert_eq!(env.calc(34_902, 2, &pet, Some(&owner), 0), 128);

    // Wild Hunt R2 (62762), then R1 (62758) which C++ checks first.
    pet.known_spell_ids.push(62_762);
    assert_eq!(env.calc(34_902, 0, &pet, Some(&owner), 0), 630);
    assert_eq!(env.calc(34_902, 1, &pet, Some(&owner), 0), 286);
    assert_eq!(env.calc(34_902, 2, &pet, Some(&owner), 0), 167);
    pet.known_spell_ids.push(62_758);
    assert_eq!(env.calc(34_902, 0, &pet, Some(&owner), 0), 539);
    assert_eq!(env.calc(34_902, 1, &pet, Some(&owner), 0), 253);
    assert_eq!(env.calc(34_902, 2, &pet, Some(&owner), 0), 148);

    let mut rem = AuraScriptCtxLikeCpp::new(34_902, 0, pet.guid, pet.clone());
    env.run(Ah::OnEffectRemove, &mut rem);
    let mut reapplied = pet.clone();
    reapplied.health = 9_000;
    let mut app = AuraScriptCtxLikeCpp::new(34_902, 0, pet.guid, reapplied);
    env.run(Ah::AfterEffectApply, &mut app);
    assert!(matches!(
        app.actions.as_slice(),
        [ScriptActionLikeCpp::ModifyHealth {
            target,
            delta: -3_500
        }] if *target == pet.guid
    ));
    cleanup_all_aura_states_for_unit_like_cpp(owner.guid);
    cleanup_all_aura_states_for_unit_like_cpp(pet.guid);
}

#[test]
fn hunter_pet_scaling_02_to_04_and_passives() {
    let env = PetHarness::new([
        (34_903, "spell_hun_pet_scaling_02"),
        (34_904, "spell_hun_pet_scaling_03"),
        (61_017, "spell_hun_pet_scaling_04"),
        (19_591, "spell_hun_pet_passive_crit"),
        (20_784, "spell_hun_pet_passive_damage_done"),
        (68_361, "spell_hun_animal_handler"),
    ]);
    let mut owner = player_snap(905);
    pet::set_pet_owner_stats(
        owner.guid,
        &PetOwnerStatsLikeCpp {
            armor: 3_000,
            res_fire: 100,
            res_frost: 200,
            res_nature: 300,
            res_shadow: 400,
            res_arcane: 500,
            mod_hit_chance: 2.0,
            rating_hit_melee: 6.1,
            mod_spell_hit_chance: 1.0,
            rating_hit_spell: 4.9,
            mod_expertise: 3.0,
            rating_expertise: 9.2,
            ..PetOwnerStatsLikeCpp::default()
        },
    );
    let mut pet = pet_snap(1_132, 905, 8_000, 8_000);

    // scaling_02: EF0=Fire, EF1=Frost, EF2=Nature.
    assert_eq!(env.calc(34_903, 0, &pet, Some(&owner), 0), 40);
    assert_eq!(env.calc(34_903, 1, &pet, Some(&owner), 0), 80);
    assert_eq!(env.calc(34_903, 2, &pet, Some(&owner), 0), 120);

    // scaling_03: EF0=Shadow, EF1=Arcane, EF2=Armor(35%).
    assert_eq!(env.calc(34_904, 0, &pet, Some(&owner), 0), 160);
    assert_eq!(env.calc(34_904, 1, &pet, Some(&owner), 0), 200);
    assert_eq!(env.calc(34_904, 2, &pet, Some(&owner), 0), 1_050);

    // scaling_04: melee hit=8, spell hit=5, expertise=12.
    assert_eq!(env.calc(61_017, 0, &pet, Some(&owner), 0), 8);
    assert_eq!(env.calc(61_017, 1, &pet, Some(&owner), 0), 5);
    assert_eq!(env.calc(61_017, 2, &pet, Some(&owner), 0), 12);

    // passive_crit: +4 on EF0 and EF1.
    assert_eq!(env.calc(19_591, 0, &pet, Some(&owner), 1), 5);
    assert_eq!(env.calc(19_591, 1, &pet, Some(&owner), 2), 6);

    // passive_damage_done: Cobra Reflexes R1 (-15) and R2 (-30).
    assert_eq!(env.calc(20_784, 0, &pet, Some(&owner), 0), 0);
    pet.active_aura_spell_ids.push(61_682);
    assert_eq!(env.calc(20_784, 0, &pet, Some(&owner), 0), -15);
    pet.active_aura_spell_ids.push(61_683);
    assert_eq!(env.calc(20_784, 0, &pet, Some(&owner), 0), -30);

    // animal_handler: overwrites amount with 0 -> 5 (R1) -> 10 (R2).
    assert_eq!(env.calc(68_361, 0, &pet, Some(&owner), 99), 0);
    owner.active_aura_spell_ids.push(34_453);
    assert_eq!(env.calc(68_361, 0, &pet, Some(&owner), 99), 5);
    owner.active_aura_spell_ids.push(34_454);
    assert_eq!(env.calc(68_361, 0, &pet, Some(&owner), 99), 10);
    cleanup_all_aura_states_for_unit_like_cpp(owner.guid);
}

#[test]
fn dk_avoidance_pet_scaling_and_rune_weapon_scaling_match_cpp() {
    let env = PetHarness::new([
        (62_137, "spell_dk_avoidance_passive"),
        (54_566, "spell_dk_pet_scaling_01"),
        (51_996, "spell_dk_pet_scaling_02"),
        (61_697, "spell_dk_pet_scaling_03"),
        (51_906, "spell_dk_rune_weapon_scaling_02"),
    ]);
    let mut owner = player_snap(906);
    pet::set_pet_owner_stats(
        owner.guid,
        &PetOwnerStatsLikeCpp {
            stamina: 500,
            strength: 800,
            melee_attack_power: 4_200,
            base_attack_damage: 1_350,
            mod_attack_speed_pct_base: 0.75,
            mod_hit_chance: 3.0,
            rating_hit_melee: 5.0,
            mod_spell_hit_chance: 4.0,
            rating_hit_spell: 7.0,
            ..PetOwnerStatsLikeCpp::default()
        },
    );
    let army_ghoul = guardian_snap(24_207, 906, 4_000, 4_000);
    let risen_ghoul = guardian_snap(26_125, 906, 6_500, 12_000);
    let drw = guardian_snap(27_893, 906, 5_000, 5_000);

    // Avoidance: Army ghoul = -90; Risen ghoul = 0 -> -45 (R1) -> -90 (R2).
    assert_eq!(env.calc(62_137, 0, &army_ghoul, Some(&owner), 0), -90);
    assert_eq!(env.calc(62_137, 0, &risen_ghoul, Some(&owner), 0), 0);
    owner.active_aura_spell_ids.push(55_620);
    assert_eq!(env.calc(62_137, 0, &risen_ghoul, Some(&owner), 0), -45);
    owner.active_aura_spell_ids.push(55_623);
    assert_eq!(env.calc(62_137, 0, &risen_ghoul, Some(&owner), 0), -90);

    // DK pet_scaling_01: EF0 stam*0.3=150; EF1 str*0.7=560; health restore across remove/apply.
    assert_eq!(env.calc(54_566, 0, &risen_ghoul, Some(&owner), 0), 150);
    assert_eq!(env.calc(54_566, 1, &risen_ghoul, Some(&owner), 0), 560);
    let mut rem = AuraScriptCtxLikeCpp::new(54_566, 0, risen_ghoul.guid, risen_ghoul.clone());
    rem.target = Some(owner.clone());
    env.run(Ah::OnEffectRemove, &mut rem);
    let mut reapplied = risen_ghoul.clone();
    reapplied.health = 10_000;
    let mut app = AuraScriptCtxLikeCpp::new(54_566, 0, risen_ghoul.guid, reapplied);
    app.target = Some(owner.clone());
    env.run(Ah::AfterEffectApply, &mut app);
    assert!(matches!(
        app.actions.as_slice(),
        [ScriptActionLikeCpp::ModifyHealth {
            target,
            delta: -3_500
        }] if *target == risen_ghoul.guid
    ));

    // DK pet_scaling_02 (EF1 only = 25), pet_scaling_03 (EF0=8, EF1=11).
    assert_eq!(env.calc(51_996, 0, &risen_ghoul, Some(&owner), 10), 10);
    assert_eq!(env.calc(51_996, 1, &risen_ghoul, Some(&owner), 0), 25);
    assert_eq!(env.calc(61_697, 0, &risen_ghoul, Some(&owner), 0), 8);
    assert_eq!(env.calc(61_697, 1, &risen_ghoul, Some(&owner), 0), 11);

    // DK rune_weapon_scaling_02: EF0 sets Guardian bonus damage (4200) and adds 1350; EF1=25.
    assert_eq!(env.calc(51_906, 0, &drw, Some(&owner), 0), 1_350);
    let drw_state = get_aura_script_state_like_cpp(drw.guid, 51_906, drw.guid).unwrap();
    assert_eq!(drw_state.i32_slots[0], 4_200);
    assert_eq!(env.calc(51_906, 1, &drw, Some(&owner), 0), 25);

    cleanup_all_aura_states_for_unit_like_cpp(owner.guid);
    cleanup_all_aura_states_for_unit_like_cpp(risen_ghoul.guid);
    cleanup_all_aura_states_for_unit_like_cpp(drw.guid);
}
