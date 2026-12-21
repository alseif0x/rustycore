use super::*;
use crate::{Creature, Player, UnitVisibilityContext, UpdateFieldVisibilityFlags};

fn unit(counter: i64) -> Unit {
    let mut unit = Unit::new(true);
    unit.world_mut()
        .object_mut()
        .create(ObjectGuid::new(1, counter));
    unit
}

fn player(counter: i64) -> Player {
    let mut player = Player::new(None, false);
    player
        .unit_mut()
        .world_mut()
        .object_mut()
        .create(ObjectGuid::create_player(1, counter));
    player
}

fn creature(counter: i64) -> Creature {
    let mut creature = Creature::new(true);
    creature
        .unit_mut()
        .world_mut()
        .object_mut()
        .create(ObjectGuid::create_creature_like_cpp(1, 571, 9_101, counter));
    creature
}

fn context(
    distance_allowed: bool,
    corpse_visibility: bool,
    player_group_visibility: bool,
) -> UnitVisibilityContext {
    UnitVisibilityContext {
        distance_allowed,
        corpse_visibility,
        player_group_visibility,
        player_group_always_detectable: false,
    }
}

#[test]
fn distance_result_precedes_gm_visibility() {
    let seer = unit(1);
    let mut target = unit(2);
    target.set_server_side_gm_visibility_like_cpp(1);
    let mut seer = seer;
    seer.set_server_side_gm_visibility_detect_like_cpp(1);

    assert!(!seer.can_see_or_detect_unit_with_context(
        &target,
        false,
        false,
        false,
        context(false, false, false),
    ));
    assert!(seer.can_see_or_detect_unit_with_context(
        &target,
        false,
        false,
        false,
        context(true, false, false),
    ));
}

#[test]
fn phase_private_smooth_and_conditions_gates_precede_context_exceptions() {
    let mut seer = player(11);
    let mut target = player(12);
    let seer_guid = seer.unit().world().object().guid();
    target
        .unit_mut()
        .set_server_side_ghost_visibility_like_cpp(0x2);
    let bypasses = context(true, true, true);

    seer.unit_mut().world_mut().phase_shift_mut().insert(10);
    target.unit_mut().world_mut().phase_shift_mut().insert(20);
    assert!(!seer.unit().can_see_or_detect_unit_with_context(
        target.unit(),
        true,
        true,
        false,
        bypasses,
    ));

    seer.unit_mut().world_mut().phase_shift_mut().clear();
    target.unit_mut().world_mut().phase_shift_mut().clear();
    target
        .unit_mut()
        .set_private_object_owner_like_cpp(ObjectGuid::new(1, 99));
    assert!(!seer.unit().can_see_or_detect_unit_with_context(
        target.unit(),
        true,
        true,
        false,
        bypasses,
    ));

    target
        .unit_mut()
        .set_private_object_owner_like_cpp(ObjectGuid::EMPTY);
    target
        .unit_mut()
        .world_mut()
        .get_or_create_smooth_phasing_like_cpp()
        .set_viewer_dependent_info_like_cpp(seer_guid, crate::SmoothPhasingInfoLikeCpp::default());
    assert!(!seer.unit().can_see_or_detect_unit_with_context(
        target.unit(),
        true,
        true,
        false,
        bypasses,
    ));

    target
        .unit_mut()
        .world_mut()
        .smooth_phasing_mut_like_cpp()
        .unwrap()
        .disable_replacement_for_seer_like_cpp(seer_guid);
    target
        .unit_mut()
        .set_object_id_visibility_conditions_met_like_cpp(false);
    assert!(!seer.unit().can_see_or_detect_unit_with_context(
        target.unit(),
        true,
        true,
        false,
        bypasses,
    ));
}

#[test]
fn always_visible_short_circuit_stays_before_distance_gate() {
    let seer = unit(21);
    let mut target = unit(22);
    target.set_always_visible_for_seer_like_cpp(true);

    assert!(seer.can_see_or_detect_unit_with_context(
        &target,
        false,
        false,
        false,
        context(false, false, false),
    ));
}

#[test]
fn corpse_exception_skips_only_ghost_gate() {
    let seer = player(31);
    let mut target = creature(32);
    target
        .unit_mut()
        .set_server_side_ghost_visibility_like_cpp(0x2);
    let corpse_exception = context(true, true, false);

    assert!(seer.unit().can_see_or_detect_unit_with_context(
        target.unit(),
        false,
        true,
        false,
        corpse_exception,
    ));

    target
        .unit_mut()
        .set_invisible_due_to_despawn_like_cpp(true);
    assert!(!seer.unit().can_see_or_detect_unit_with_context(
        target.unit(),
        false,
        true,
        false,
        corpse_exception,
    ));

    target
        .unit_mut()
        .set_invisible_due_to_despawn_like_cpp(false);
    target.unit_mut().set_stealth_like_cpp(0, 10_000);
    target
        .unit_mut()
        .world_mut()
        .relocate(wow_core::Position::new(10.0, 0.0, 0.0, 0.0));
    assert!(!seer.unit().can_see_or_detect_unit_with_context(
        target.unit(),
        false,
        true,
        false,
        corpse_exception,
    ));
}

#[test]
fn corpse_exception_requires_a_player_seer_even_for_creature_targets() {
    let mut seer = creature(33);
    let mut target = creature(34);
    seer.unit_mut()
        .set_server_side_ghost_visibility_detect_like_cpp(0x1);
    target
        .unit_mut()
        .set_server_side_ghost_visibility_like_cpp(0x2);

    assert!(!seer.unit().can_see_or_detect_unit_with_context(
        target.unit(),
        false,
        true,
        false,
        context(true, true, false),
    ));
}

#[test]
fn group_exception_requires_actual_player_objects_and_player_seer() {
    let mut seer = player(41);
    let mut target = player(42);
    seer.unit_mut()
        .set_server_side_ghost_visibility_detect_like_cpp(0x1);
    target
        .unit_mut()
        .set_server_side_ghost_visibility_like_cpp(0x2);
    assert_eq!(seer.unit().server_side_ghost_visibility_detect(), 0x1);
    assert_eq!(target.unit().server_side_ghost_visibility(), 0x2);

    let group_exception = context(true, false, true);
    assert!(seer.unit().can_see_or_detect_unit_with_context(
        target.unit(),
        true,
        true,
        false,
        group_exception,
    ));
    assert!(!seer.unit().can_see_or_detect_unit_with_context(
        target.unit(),
        true,
        false,
        false,
        group_exception,
    ));

    let mut creature_target = creature(43);
    creature_target
        .unit_mut()
        .set_server_side_ghost_visibility_like_cpp(0x2);
    assert!(!seer.unit().can_see_or_detect_unit_with_context(
        creature_target.unit(),
        true,
        true,
        false,
        group_exception,
    ));

    let mut creature_seer = creature(44);
    creature_seer
        .unit_mut()
        .set_server_side_ghost_visibility_detect_like_cpp(0x1);
    assert!(!creature_seer.unit().can_see_or_detect_unit_with_context(
        target.unit(),
        true,
        true,
        false,
        group_exception,
    ));
}

#[test]
fn unit_update_field_flags_cover_owner_and_empath_like_cpp() {
    let mut target = unit(50);
    let self_guid = target.world().object().guid();
    let owner_guid = ObjectGuid::create_player(1, 51);
    let empath_caster = ObjectGuid::create_player(1, 52);
    let stranger = ObjectGuid::create_player(1, 53);

    assert_eq!(
        target.update_field_flags_for_like_cpp(ObjectGuid::EMPTY),
        UpdateFieldVisibilityFlags::empty()
    );
    assert_eq!(
        target.update_field_flags_for_like_cpp(self_guid),
        UpdateFieldVisibilityFlags::OWNER
    );
    assert_eq!(
        target.update_field_flags_for_like_cpp(owner_guid),
        UpdateFieldVisibilityFlags::empty()
    );

    target.subsystems_mut().control.owner_guid = Some(owner_guid);
    assert_eq!(
        target.update_field_flags_for_like_cpp(owner_guid),
        UpdateFieldVisibilityFlags::OWNER
    );

    // Empathy aura alone without UNIT_DYNFLAG_SPECIALINFO does NOT grant EMPATH.
    let empath_aura = AppliedAuraRef::new(1462, empath_caster, 0, 1);
    target
        .subsystems_mut()
        .auras
        .register_applied_aura_type_like_cpp(empath_aura, crate::SPELL_AURA_EMPATHY_LIKE_CPP);
    assert_eq!(
        target.update_field_flags_for_like_cpp(empath_caster),
        UpdateFieldVisibilityFlags::empty()
    );

    // Adding UNIT_DYNFLAG_SPECIALINFO grants EMPATH only to the aura caster.
    target
        .world_mut()
        .object_mut()
        .set_dynamic_flag(crate::UNIT_DYNFLAG_SPECIALINFO_LIKE_CPP);
    assert_eq!(
        target.update_field_flags_for_like_cpp(empath_caster),
        UpdateFieldVisibilityFlags::EMPATH
    );
    assert_eq!(
        target.update_field_flags_for_like_cpp(stranger),
        UpdateFieldVisibilityFlags::empty()
    );
    assert_eq!(
        target.update_field_flags_for_like_cpp(owner_guid),
        UpdateFieldVisibilityFlags::OWNER
    );
}

#[test]
fn player_update_field_flags_combine_unit_flags_with_party_member_like_cpp() {
    let mut subject = player(60);
    let subject_guid = subject.guid();
    let teammate = ObjectGuid::create_player(1, 61);
    let stranger = ObjectGuid::create_player(1, 62);

    assert_eq!(
        subject.update_field_flags_for_like_cpp(ObjectGuid::EMPTY, true),
        UpdateFieldVisibilityFlags::empty()
    );
    assert_eq!(
        subject.update_field_flags_for_like_cpp(subject_guid, false),
        UpdateFieldVisibilityFlags::OWNER | UpdateFieldVisibilityFlags::PARTY_MEMBER
    );
    assert_eq!(
        subject.update_field_flags_for_like_cpp(teammate, true),
        UpdateFieldVisibilityFlags::PARTY_MEMBER
    );
    assert_eq!(
        subject.update_field_flags_for_like_cpp(stranger, false),
        UpdateFieldVisibilityFlags::empty()
    );

    let empath_aura = AppliedAuraRef::new(1462, teammate, 0, 1);
    subject
        .unit_mut()
        .subsystems_mut()
        .auras
        .register_applied_aura_type_like_cpp(empath_aura, crate::SPELL_AURA_EMPATHY_LIKE_CPP);
    subject
        .unit_mut()
        .world_mut()
        .object_mut()
        .set_dynamic_flag(crate::UNIT_DYNFLAG_SPECIALINFO_LIKE_CPP);
    assert_eq!(
        subject.update_field_flags_for_like_cpp(teammate, true),
        UpdateFieldVisibilityFlags::PARTY_MEMBER | UpdateFieldVisibilityFlags::EMPATH
    );
    assert_eq!(
        subject.update_field_flags_for_like_cpp(teammate, false),
        UpdateFieldVisibilityFlags::EMPATH
    );
}
