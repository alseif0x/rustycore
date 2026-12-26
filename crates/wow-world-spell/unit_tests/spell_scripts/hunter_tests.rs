// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Unit tests for all 25 Hunter `SpellScript` + `AuraScript` bindings ported
//! from `spell_hunter.cpp` (`P2.246`).

use std::collections::HashSet;

use wow_constants::SpellCastResult;
use wow_core::ObjectGuid;
use wow_core::guid::HighGuid;
use wow_data::SpellScriptNamesStoreLikeCpp;
use wow_data::spell::aura_types;

use crate::spell_scripts::classes::hunter;
use crate::spell_scripts::{
    AuraHookKindLikeCpp as Ah, AuraScriptCtxLikeCpp, ScriptActionLikeCpp as Act,
    SpellCastScriptStateLikeCpp, SpellHookKindLikeCpp as Sh, SpellScriptCtxLikeCpp,
    SpellScriptRegistryLikeCpp, UnitScriptSnapshotLikeCpp, cleanup_aura_state_like_cpp,
    dispatch_aura_hook_with_registry_like_cpp, dispatch_spell_hook_with_registry_like_cpp,
    get_aura_script_state_like_cpp,
};

struct Harness {
    reg: SpellScriptRegistryLikeCpp,
    store: SpellScriptNamesStoreLikeCpp,
}

impl Harness {
    fn new(pairs: &[(u32, &'static str)]) -> Self {
        let mut reg = SpellScriptRegistryLikeCpp::new();
        hunter::register(&mut reg);
        let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp(pairs.iter().copied());
        Self { reg, store }
    }

    fn spell(&self, hook: Sh, ctx: &mut SpellScriptCtxLikeCpp<'_>) {
        let ran =
            dispatch_spell_hook_with_registry_like_cpp(&self.reg, Some(&self.store), hook, ctx);
        assert_eq!(ran, 1, "expected 1 spell script for {}", ctx.spell_id);
    }

    fn aura(&self, hook: Ah, ctx: &mut AuraScriptCtxLikeCpp) {
        let ran =
            dispatch_aura_hook_with_registry_like_cpp(&self.reg, Some(&self.store), hook, ctx);
        assert_eq!(ran, 1, "expected 1 aura script for {}", ctx.spell_id);
    }
}

fn player_snap(low: i64, level: u8) -> UnitScriptSnapshotLikeCpp {
    let mut snap =
        UnitScriptSnapshotLikeCpp::minimal_like_cpp(ObjectGuid::create_player(1, low), 0);
    snap.level = level;
    snap.health = 10_000;
    snap.max_health = 10_000;
    snap
}

fn pet_guid(low: i64) -> ObjectGuid {
    ObjectGuid::create_world_object(HighGuid::Pet, 0, 1, 0, 0, 1_500, low)
}

fn creature_snap(low: i64, level: u8) -> UnitScriptSnapshotLikeCpp {
    let guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 299, low);
    let mut snap = UnitScriptSnapshotLikeCpp::minimal_like_cpp(guid, 0);
    snap.level = level;
    snap.health = 5_000;
    snap.max_health = 5_000;
    snap
}

fn cast_ids(actions: &[Act]) -> Vec<u32> {
    actions
        .iter()
        .filter_map(|act| match act {
            Act::CastSpell { spell_id, .. } => Some(*spell_id),
            _ => None,
        })
        .collect()
}

#[test]
fn registers_all_25_exact_hunter_script_names() {
    let mut reg = SpellScriptRegistryLikeCpp::new();
    hunter::register(&mut reg);
    assert_eq!(hunter::SCRIPT_NAMES.len(), 25);
    assert_eq!(reg.len(), 25);

    let unique: HashSet<&str> = hunter::SCRIPT_NAMES.iter().copied().collect();
    assert_eq!(unique.len(), 25);
    for &name in hunter::SCRIPT_NAMES {
        assert!(reg.contains(name), "missing hunter script `{name}`");
    }

    let spell_only = [
        "spell_hun_exhilaration",
        "spell_hun_last_stand_pet",
        "spell_hun_latent_poison_damage",
        "spell_hun_latent_poison_trigger",
        "spell_hun_latent_poison_injectors_damage",
        "spell_hun_latent_poison_injectors_trigger",
        "spell_hun_masters_call",
        "spell_hun_multi_shot",
        "spell_hun_pet_heart_of_the_phoenix",
        "spell_hun_posthaste",
        "spell_hun_rapid_fire_damage",
        "spell_hun_scatter_shot",
        "spell_hun_steady_shot",
        "spell_hun_tame_beast",
    ];
    for name in spell_only {
        let (_, binding) = reg.get(name).expect("spell script registered");
        assert!(binding.has_spell() && !binding.has_aura(), "{name}");
    }

    let aura_only = [
        "spell_hun_a_murder_of_crows",
        "spell_hun_aspect_cheetah",
        "spell_hun_cobra_sting",
        "spell_hun_explosive_shot",
        "spell_hun_hunting_party",
        "spell_hun_misdirection",
        "spell_hun_misdirection_proc",
        "spell_hun_rapid_fire",
        "spell_hun_roar_of_sacrifice",
        "spell_hun_t9_4p_bonus",
        "spell_hun_t29_2p_marksmanship_bonus",
    ];
    for name in aura_only {
        let (_, binding) = reg.get(name).expect("aura script registered");
        assert!(binding.has_aura() && !binding.has_spell(), "{name}");
    }
}

#[test]
fn a_murder_of_crows_ticks_damage_plus_four_visuals_and_resets_cd_on_death() {
    let h = Harness::new(&[(131_894, "spell_hun_a_murder_of_crows")]);
    let caster = ObjectGuid::create_player(1, 10);
    let target = creature_snap(100, 80);

    let mut ctx = AuraScriptCtxLikeCpp::new(131_894, 0, caster, target.clone());
    h.aura(Ah::OnEffectPeriodic, &mut ctx);
    assert_eq!(
        cast_ids(&ctx.actions),
        vec![131_900, 131_637, 131_951, 131_952, 131_952]
    );

    let mut death = AuraScriptCtxLikeCpp::new(131_894, 0, caster, target.clone());
    death.remove_mode = 6; // AURA_REMOVE_BY_DEATH
    h.aura(Ah::OnEffectRemove, &mut death);
    assert_eq!(
        death.actions,
        vec![Act::ResetCooldown {
            target: caster,
            spell_id: 131_894
        }]
    );

    let mut expire = AuraScriptCtxLikeCpp::new(131_894, 0, caster, target);
    expire.remove_mode = 5;
    h.aura(Ah::OnEffectRemove, &mut expire);
    assert!(expire.actions.is_empty());
}

#[test]
fn aspect_cheetah_cobra_sting_and_exhilaration_match_cpp() {
    let h = Harness::new(&[
        (186_257, "spell_hun_aspect_cheetah"),
        (378_750, "spell_hun_cobra_sting"),
        (109_304, "spell_hun_exhilaration"),
    ]);

    let owner = player_snap(11, 80);
    let mut expire = AuraScriptCtxLikeCpp::new(186_257, 0, owner.guid, owner.clone());
    expire.remove_mode = 5;
    h.aura(Ah::AfterEffectRemove, &mut expire);
    assert_eq!(cast_ids(&expire.actions), vec![186_258]);

    let mut cancel = AuraScriptCtxLikeCpp::new(186_257, 0, owner.guid, owner.clone());
    cancel.remove_mode = 3;
    h.aura(Ah::AfterEffectRemove, &mut cancel);
    assert!(cancel.actions.is_empty());

    let mut cobra = AuraScriptCtxLikeCpp::new(378_750, 0, owner.guid, owner.clone());
    cobra.amount = 0;
    h.aura(Ah::DoCheckEffectProc, &mut cobra);
    assert!(!cobra.allow_proc);
    cobra.amount = 100;
    h.aura(Ah::DoCheckEffectProc, &mut cobra);
    assert!(cobra.allow_proc);

    let mut caster_r2 = owner;
    caster_r2.pet_guid = Some(pet_guid(20));
    caster_r2.active_aura_spell_ids.push(231_546);
    let mut state = SpellCastScriptStateLikeCpp::default();
    let mut exh_ok = SpellScriptCtxLikeCpp::new(109_304, caster_r2.clone(), None, &mut state);
    h.spell(Sh::OnHit, &mut exh_ok);
    assert_eq!(cast_ids(&exh_ok.actions), vec![128_594]);

    caster_r2.active_aura_spell_ids.push(155_228); // Lone Wolf blocks pet heal
    let mut exh_lw = SpellScriptCtxLikeCpp::new(109_304, caster_r2, None, &mut state);
    h.spell(Sh::OnHit, &mut exh_lw);
    assert!(exh_lw.actions.is_empty());
}

#[test]
fn explosive_shot_hunting_party_last_stand_and_phoenix_match_cpp() {
    let h = Harness::new(&[
        (212_431, "spell_hun_explosive_shot"),
        (212_658, "spell_hun_hunting_party"),
        (53_478, "spell_hun_last_stand_pet"),
        (55_709, "spell_hun_pet_heart_of_the_phoenix"),
    ]);

    let hunter = player_snap(12, 80);
    let mut exp = AuraScriptCtxLikeCpp::new(212_431, 0, hunter.guid, creature_snap(101, 80));
    h.aura(Ah::OnEffectPeriodic, &mut exp);
    assert_eq!(cast_ids(&exp.actions), vec![212_680]);

    let mut hp = AuraScriptCtxLikeCpp::new(212_658, 0, hunter.guid, hunter.clone());
    hp.amount = 12;
    h.aura(Ah::OnEffectProc, &mut hp);
    assert!(hp.prevent_default_action);
    assert_eq!(
        hp.actions,
        vec![
            Act::ModifyCooldown {
                target: hunter.guid,
                spell_id: 109_304,
                delta_ms: -12_000,
            },
            Act::ModifyCooldown {
                target: hunter.guid,
                spell_id: 128_594,
                delta_ms: -12_000,
            },
        ]
    );

    let mut pet = UnitScriptSnapshotLikeCpp::minimal_like_cpp(pet_guid(30), 0);
    pet.max_health = 20_000;
    let mut state = SpellCastScriptStateLikeCpp::default();
    let mut ls = SpellScriptCtxLikeCpp::new(53_478, pet.clone(), None, &mut state);
    h.spell(Sh::EffectHitTarget, &mut ls);
    assert!(matches!(
        ls.actions.as_slice(),
        [Act::CastSpell {
            spell_id: 53_479,
            bp: [Some(6_000), None, None],
            ..
        }]
    ));

    let mut phx = SpellScriptCtxLikeCpp::new(55_709, pet.clone(), None, &mut state);
    phx.original_caster_guid = Some(hunter.guid);
    h.spell(Sh::EffectHitTarget, &mut phx);
    assert_eq!(cast_ids(&phx.actions), vec![54_114, 55_711]);
    assert!(matches!(
        &phx.actions[0],
        Act::CastSpell { caster, target, spell_id: 54_114, bp: [Some(100), None, None], .. }
            if *caster == hunter.guid && *target == pet.guid
    ));

    pet.active_aura_spell_ids.push(55_711);
    let mut blocked = SpellScriptCtxLikeCpp::new(55_709, pet, None, &mut state);
    blocked.original_caster_guid = Some(hunter.guid);
    h.spell(Sh::EffectHitTarget, &mut blocked);
    assert!(blocked.actions.is_empty());
}

#[test]
fn latent_poison_and_injectors_trigger_scale_and_remove_stacks() {
    let h = Harness::new(&[
        (19_434, "spell_hun_latent_poison_trigger"),
        (378_016, "spell_hun_latent_poison_damage"),
        (186_270, "spell_hun_latent_poison_injectors_trigger"),
        (336_904, "spell_hun_latent_poison_injectors_damage"),
    ]);
    let caster = player_snap(13, 80);
    let mut target = creature_snap(102, 80);
    target.active_aura_spell_ids.extend([378_015, 336_903]);
    target
        .active_aura_stacks
        .extend([(378_015, 6), (336_903, 4)]);

    let mut state = SpellCastScriptStateLikeCpp::default();
    let mut trig =
        SpellScriptCtxLikeCpp::new(19_434, caster.clone(), Some(target.clone()), &mut state);
    h.spell(Sh::AfterHit, &mut trig);
    assert_eq!(cast_ids(&trig.actions), vec![378_016]);

    let mut dmg =
        SpellScriptCtxLikeCpp::new(378_016, caster.clone(), Some(target.clone()), &mut state);
    dmg.hit_damage = 250;
    h.spell(Sh::OnHit, &mut dmg);
    assert_eq!(dmg.hit_damage, 1_500);
    assert!(matches!(
        dmg.actions.as_slice(),
        [Act::RemoveAura { spell_id: 378_015, caster_filter: Some(c), .. }] if *c == caster.guid
    ));

    let mut inj_trig =
        SpellScriptCtxLikeCpp::new(186_270, caster.clone(), Some(target.clone()), &mut state);
    h.spell(Sh::AfterHit, &mut inj_trig);
    assert_eq!(cast_ids(&inj_trig.actions), vec![336_904]);

    let mut inj_dmg = SpellScriptCtxLikeCpp::new(336_904, caster, Some(target), &mut state);
    inj_dmg.hit_damage = 300;
    h.spell(Sh::OnHit, &mut inj_dmg);
    assert_eq!(inj_dmg.hit_damage, 1_200);
    assert!(matches!(
        inj_dmg.actions.as_slice(),
        [Act::RemoveAura {
            spell_id: 336_903,
            ..
        }]
    ));
}

#[test]
fn masters_call_checks_pet_and_dispatches_dummy_and_script_effects() {
    let h = Harness::new(&[(53_271, "spell_hun_masters_call")]);
    let mut caster = player_snap(14, 80);
    let ally = player_snap(15, 80);
    let mut state = SpellCastScriptStateLikeCpp::default();

    let mut no_pet =
        SpellScriptCtxLikeCpp::new(53_271, caster.clone(), Some(ally.clone()), &mut state);
    h.spell(Sh::CheckCast, &mut no_pet);
    assert_eq!(
        no_pet.custom_cast_result,
        Some(SpellCastResult::NoPet as u8)
    );

    let pet = pet_guid(31);
    caster.pet_guid = Some(pet);
    let mut no_target = SpellScriptCtxLikeCpp::new(53_271, caster.clone(), None, &mut state);
    h.spell(Sh::CheckCast, &mut no_target);
    assert_eq!(
        no_target.custom_cast_result,
        Some(SpellCastResult::BadTargets as u8)
    );

    let mut eff0 =
        SpellScriptCtxLikeCpp::new(53_271, caster.clone(), Some(ally.clone()), &mut state);
    eff0.effect_index = 0;
    eff0.effect_value = 54_216;
    h.spell(Sh::EffectHitTarget, &mut eff0);
    assert!(matches!(
        eff0.actions.as_slice(),
        [Act::CastSpell { caster: c, target: t, spell_id: 54_216, .. }]
            if *c == pet && *t == ally.guid
    ));

    let mut eff1 = SpellScriptCtxLikeCpp::new(53_271, caster, Some(ally.clone()), &mut state);
    eff1.effect_index = 1;
    h.spell(Sh::EffectHitTarget, &mut eff1);
    assert!(matches!(
        eff1.actions.as_slice(),
        [Act::CastSpell { caster: c, target: t, spell_id: 62_305, .. }]
            if *c == ally.guid && *t == ally.guid
    ));
}

#[test]
fn misdirection_procs_35079_and_unregisters_redirect_on_removal() {
    let h = Harness::new(&[
        (34_477, "spell_hun_misdirection"),
        (35_079, "spell_hun_misdirection_proc"),
    ]);
    let owner = player_snap(16, 80);
    cleanup_aura_state_like_cpp(owner.guid, 34_477, owner.guid);
    cleanup_aura_state_like_cpp(owner.guid, 35_079, owner.guid);

    let mut proc_ctx = AuraScriptCtxLikeCpp::new(34_477, 1, owner.guid, owner.clone());
    h.aura(Ah::OnEffectProc, &mut proc_ctx);
    assert!(proc_ctx.prevent_default_action);
    assert_eq!(cast_ids(&proc_ctx.actions), vec![35_079]);

    let mut default_rem = AuraScriptCtxLikeCpp::new(34_477, 1, owner.guid, owner.clone());
    default_rem.remove_mode = 1;
    h.aura(Ah::AfterEffectRemove, &mut default_rem);
    assert!(get_aura_script_state_like_cpp(owner.guid, 34_477, owner.guid).is_none());

    let mut with_proc = owner.clone();
    with_proc.active_aura_spell_ids.push(35_079);
    let mut keep_ctx = AuraScriptCtxLikeCpp::new(34_477, 1, owner.guid, with_proc);
    keep_ctx.remove_mode = 5;
    h.aura(Ah::AfterEffectRemove, &mut keep_ctx);
    assert!(get_aura_script_state_like_cpp(owner.guid, 34_477, owner.guid).is_none());

    let mut expire_clean = AuraScriptCtxLikeCpp::new(34_477, 1, owner.guid, owner.clone());
    expire_clean.remove_mode = 5;
    h.aura(Ah::AfterEffectRemove, &mut expire_clean);
    let st = get_aura_script_state_like_cpp(owner.guid, 34_477, owner.guid)
        .expect("redirect unregistration recorded");
    assert_ne!(st.flag_bits & hunter::MISDIRECTION_REDIRECT_CLEARED_FLAG, 0);
    assert_eq!(st.i32_slots[0], 34_477);

    let mut proc_rem = AuraScriptCtxLikeCpp::new(35_079, 0, owner.guid, owner.clone());
    h.aura(Ah::AfterEffectRemove, &mut proc_rem);
    let proc_st = get_aura_script_state_like_cpp(owner.guid, 35_079, owner.guid)
        .expect("proc redirect unregistration recorded");
    assert_ne!(
        proc_st.flag_bits & hunter::MISDIRECTION_REDIRECT_CLEARED_FLAG,
        0
    );
    cleanup_aura_state_like_cpp(owner.guid, 34_477, owner.guid);
    cleanup_aura_state_like_cpp(owner.guid, 35_079, owner.guid);
}

#[test]
fn multi_shot_posthaste_rapid_fire_scatter_and_steady_shot_match_cpp() {
    let h = Harness::new(&[
        (2_643, "spell_hun_multi_shot"),
        (781, "spell_hun_posthaste"),
        (257_044, "spell_hun_rapid_fire"),
        (257_045, "spell_hun_rapid_fire_damage"),
        (37_506, "spell_hun_scatter_shot"),
        (56_641, "spell_hun_steady_shot"),
    ]);

    let mut caster = player_snap(17, 80);
    let mut state = SpellCastScriptStateLikeCpp::default();
    let mut ms_non_mm = SpellScriptCtxLikeCpp::new(2_643, caster.clone(), None, &mut state);
    h.spell(Sh::OnHit, &mut ms_non_mm);
    assert!(ms_non_mm.actions.is_empty());

    caster.active_aura_spell_ids.extend([137_016, 109_215]);
    let mut ms_mm = SpellScriptCtxLikeCpp::new(2_643, caster.clone(), None, &mut state);
    h.spell(Sh::OnHit, &mut ms_mm);
    assert_eq!(cast_ids(&ms_mm.actions), vec![213_363]);

    let mut ph = SpellScriptCtxLikeCpp::new(781, caster.clone(), None, &mut state);
    h.spell(Sh::AfterCast, &mut ph);
    assert_eq!(cast_ids(&ph.actions), vec![118_922]);
    let removed_types: Vec<u16> = ph
        .actions
        .iter()
        .filter_map(|a| match a {
            Act::RemoveAurasByType { aura_type, .. } => Some(*aura_type),
            _ => None,
        })
        .collect();
    assert_eq!(
        removed_types,
        vec![
            aura_types::SPELL_AURA_MOD_ROOT as u16,
            aura_types::SPELL_AURA_MOD_ROOT_2 as u16,
            aura_types::SPELL_AURA_MOD_ROOT_DISABLE_GRAVITY as u16,
            aura_types::SPELL_AURA_MOD_DECREASE_SPEED as u16,
        ]
    );

    let mut rf_aura = AuraScriptCtxLikeCpp::new(257_044, 1, caster.guid, creature_snap(103, 80));
    h.aura(Ah::OnEffectPeriodic, &mut rf_aura);
    assert_eq!(cast_ids(&rf_aura.actions), vec![257_045]);

    let mut rf_dmg = SpellScriptCtxLikeCpp::new(257_045, caster.clone(), None, &mut state);
    h.spell(Sh::EffectHitTarget, &mut rf_dmg);
    assert_eq!(cast_ids(&rf_dmg.actions), vec![263_585]);

    let mut scatter = SpellScriptCtxLikeCpp::new(37_506, caster.clone(), None, &mut state);
    h.spell(Sh::EffectHitTarget, &mut scatter);
    assert_ne!(
        scatter.state.flag_bits & hunter::SCATTER_SHOT_CANCEL_ATTACK_FLAG,
        0
    );

    let mut steady = SpellScriptCtxLikeCpp::new(56_641, caster, None, &mut state);
    h.spell(Sh::OnHit, &mut steady);
    assert_eq!(cast_ids(&steady.actions), vec![77_443]);
}

#[test]
fn roar_of_sacrifice_t9_4p_and_t29_2p_procs_match_cpp() {
    let h = Harness::new(&[
        (53_480, "spell_hun_roar_of_sacrifice"),
        (67_151, "spell_hun_t9_4p_bonus"),
        (394_366, "spell_hun_t29_2p_marksmanship_bonus"),
    ]);

    let mut owner = player_snap(18, 80);
    let pet = pet_guid(32);
    let attacker = creature_snap(104, 80);

    let mut ros_check = AuraScriptCtxLikeCpp::new(53_480, 1, pet, owner.clone());
    h.aura(Ah::DoCheckEffectProc, &mut ros_check);
    assert!(!ros_check.allow_proc);

    let mut ros_proc = AuraScriptCtxLikeCpp::new(53_480, 1, pet, owner.clone());
    ros_proc.target = Some(attacker.clone());
    ros_proc.proc_damage = 1_000;
    ros_proc.amount = 20;
    h.aura(Ah::OnEffectProc, &mut ros_proc);
    assert!(ros_proc.prevent_default_action);
    assert!(matches!(
        ros_proc.actions.as_slice(),
        [Act::CastSpell { caster, target, spell_id: 67_481, bp: [Some(200), None, None], .. }]
            if *caster == attacker.guid && *target == pet
    ));

    let mut t9_no_pet = AuraScriptCtxLikeCpp::new(67_151, 0, owner.guid, owner.clone());
    h.aura(Ah::DoCheckProc, &mut t9_no_pet);
    assert!(!t9_no_pet.allow_proc);

    owner.pet_guid = Some(pet);
    let mut t9_proc = AuraScriptCtxLikeCpp::new(67_151, 0, owner.guid, owner.clone());
    h.aura(Ah::OnEffectProc, &mut t9_proc);
    assert!(t9_proc.prevent_default_action);
    assert!(matches!(
        t9_proc.actions.as_slice(),
        [Act::CastSpell { target, spell_id: 68_130, .. }] if *target == pet
    ));

    let mut t29 = AuraScriptCtxLikeCpp::new(394_366, 0, owner.guid, owner);
    t29.target = Some(attacker.clone());
    t29.proc_damage = 3_000;
    t29.amount = 10;
    h.aura(Ah::OnEffectProc, &mut t29);
    assert!(t29.prevent_default_action);
    assert!(matches!(
        t29.actions.as_slice(),
        [Act::CastSpell { target, spell_id: 394_371, bp: [Some(100), None, None], .. }]
            if *target == attacker.guid
    ));
}

#[test]
fn tame_beast_enforces_player_creature_level_pet_and_call_pet_checks() {
    let h = Harness::new(&[(1_515, "spell_hun_tame_beast")]);
    let mut state = SpellCastScriptStateLikeCpp::default();
    let check = |caster, target, state: &mut SpellCastScriptStateLikeCpp| {
        let mut ctx = SpellScriptCtxLikeCpp::new(1_515, caster, target, state);
        h.spell(Sh::CheckCast, &mut ctx);
        ctx.custom_cast_result
    };

    assert_eq!(
        check(
            creature_snap(105, 80),
            Some(creature_snap(106, 70)),
            &mut state
        ),
        Some(SpellCastResult::DontReport as u8)
    );

    let mut hunter = player_snap(19, 40);
    hunter.known_spell_ids = vec![1_515, 883];

    assert_eq!(
        check(hunter.clone(), None, &mut state),
        Some(SpellCastResult::BadImplicitTargets as u8)
    );
    assert_eq!(
        check(hunter.clone(), Some(creature_snap(107, 45)), &mut state),
        Some(SpellCastResult::Highlevel as u8)
    );

    let mut with_pet = hunter.clone();
    with_pet.pet_guid = Some(pet_guid(33));
    assert_eq!(
        check(with_pet, Some(creature_snap(108, 35)), &mut state),
        Some(SpellCastResult::AlreadyHaveSummon as u8)
    );

    let mut no_call_pet = hunter.clone();
    no_call_pet.known_spell_ids = vec![1_515];
    assert_eq!(
        check(no_call_pet, Some(creature_snap(109, 35)), &mut state),
        Some(SpellCastResult::DontReport as u8)
    );

    let owned_pet = UnitScriptSnapshotLikeCpp::minimal_like_cpp(pet_guid(34), 0);
    assert_eq!(
        check(hunter.clone(), Some(owned_pet), &mut state),
        Some(SpellCastResult::DontReport as u8)
    );
    assert_eq!(
        check(hunter, Some(creature_snap(110, 40)), &mut state),
        None
    );
}
