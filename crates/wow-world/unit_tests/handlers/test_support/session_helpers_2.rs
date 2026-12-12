// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

#![cfg(test)]

pub(crate) async fn apply_dmg(
    session: &mut crate::session::WorldSession,
    spell_id: Option<i32>,
    target_guid: wow_core::ObjectGuid,
    damage_amount: u32,
) -> Result<(), &'static str> {
    let generators = session.id_generators_for_test_like_cpp();
    wow_world_spell::apply_damage_with_generator_like_cpp(
        session,
        generators.item.as_ref(),
        spell_id,
        target_guid,
        damage_amount,
    )
    .await
}

pub(crate) async fn apply_healing(
    session: &mut crate::session::WorldSession,
    spell_id: Option<i32>,
    target_guid: wow_core::ObjectGuid,
    heal_amount: u32,
) -> Result<(), &'static str> {
    wow_world_spell::apply_heal(session, spell_id, target_guid, heal_amount).await
}

pub(crate) fn player_homebind(
    session: &crate::session::WorldSession,
) -> Option<crate::session::RepresentedHomebindLikeCpp> {
    wow_world_spell::represented_homebind_like_cpp(session)
}

pub(crate) fn add_farsight(
    session: &mut crate::session::WorldSession,
    spell_id: i32,
    effect: &wow_data::SpellEffectInfo,
    target_data: &wow_packet::packets::spell::SpellTargetData,
    spell_visual_id: u32,
    cast_time_ms: u32,
) -> Option<wow_map::map::FarsightDynamicObjectCreateOutcomeLikeCpp> {
    wow_world_spell::apply_effect_add_farsight_like_cpp(
        session,
        spell_id,
        effect,
        target_data,
        spell_visual_id,
        cast_time_ms,
    )
}

pub(crate) fn target_mechanic_mask(
    session: &crate::session::WorldSession,
    target_guid: wow_core::ObjectGuid,
) -> u64 {
    wow_world_spell::represented_target_mechanic_mask_like_cpp(session, target_guid)
}

pub(crate) fn target_creature_type_mask(
    session: &crate::session::WorldSession,
    target_guid: wow_core::ObjectGuid,
) -> u32 {
    wow_world_spell::represented_target_creature_type_mask_like_cpp(session, target_guid)
}

pub(crate) fn target_aura_state_mask(
    session: &crate::session::WorldSession,
    target_guid: wow_core::ObjectGuid,
) -> u32 {
    wow_world_spell::represented_target_aura_state_mask_like_cpp(session, target_guid)
}

pub(crate) fn target_masks(
    session: &crate::session::WorldSession,
    target_guid: wow_core::ObjectGuid,
) -> (u32, u32, u64) {
    (
        target_creature_type_mask(session, target_guid),
        target_aura_state_mask(session, target_guid),
        target_mechanic_mask(session, target_guid),
    )
}

pub(crate) fn implicit_target_conds(
    session: &crate::session::WorldSession,
    spell_id: i32,
    effect_index: u32,
) -> Option<std::sync::Arc<wow_data::ConditionContainer>> {
    wow_world_spell::implicit_target_conditions_like_cpp(session, spell_id, effect_index)
}

pub(crate) async fn apply_heal_max_hp(
    session: &mut crate::session::WorldSession,
    spell_id: i32,
    damage: i32,
    healer_guid: wow_core::ObjectGuid,
    target_guid: wow_core::ObjectGuid,
) -> Result<(), &'static str> {
    wow_world_spell::apply_heal_max_health_like_cpp(
        session,
        spell_id,
        damage,
        healer_guid,
        target_guid,
    )
    .await
}

pub(crate) async fn send_nearby_creatures(
    session: &mut crate::session::WorldSession,
    map_id: u16,
    position: &wow_core::Position,
    zone_id: u32,
) {
    let catalogs = session.creature_spawn_catalogs_for_test_like_cpp();
    wow_world_entities::send_nearby_creatures_with_catalogs_like_cpp(
        session, &catalogs, map_id, position, zone_id,
    )
    .await;
}

pub(crate) async fn update_vis(session: &mut crate::session::WorldSession) {
    let catalogs = session.creature_spawn_catalogs_for_test_like_cpp();
    wow_world_entities::update_visibility_with_catalogs_like_cpp(session, &catalogs).await;
}

pub(crate) async fn send_nearby_gos(
    session: &mut crate::session::WorldSession,
    map_id: u16,
    position: &wow_core::Position,
    zone_id: u32,
) {
    wow_world_entities::send_nearby_gameobjects(session, map_id, position, zone_id).await;
}

pub(crate) fn creature_aggro_radius(
    session: &crate::session::WorldSession,
    faction_template_id: u32,
    default_radius: f32,
) -> f32 {
    let (state, hub) = crate::session::split_world_entities_ref(session);
    state.creature_aggro_radius_for_faction_template_like_cpp(
        hub,
        faction_template_id,
        default_radius,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn creature_create_stats(
    session: &crate::session::WorldSession,
    catalogs: &wow_world_entities::CreatureSpawnCatalogsLikeCpp,
    entry: u32,
    level: u8,
    unit_class: u8,
    classification: u32,
    regen_health: bool,
    db_cur_health: u32,
    db_cur_mana: u32,
) -> wow_world_entities::CreatureCreateStatsLikeCpp {
    let (state, hub) = crate::session::split_world_entities_ref(session);
    state.creature_create_stats_with_catalogs_like_cpp(
        hub,
        catalogs,
        entry,
        level,
        unit_class,
        classification,
        regen_health,
        db_cur_health,
        db_cur_mana,
    )
}

pub(crate) fn record_go_db_phase(
    session: &mut crate::session::WorldSession,
    guid: wow_core::ObjectGuid,
    map_id: u16,
    phase_use_flags: u8,
    phase_id: u16,
    phase_group_id: u32,
    terrain_swap_map: i32,
) {
    let (state, mut hub) = crate::session::split_world_entities_mut(session);
    state.record_represented_gameobject_db_phase_shift_like_cpp(
        &mut hub,
        guid,
        map_id,
        phase_use_flags,
        phase_id,
        phase_group_id,
        terrain_swap_map,
    )
}

pub(crate) fn record_go(
    session: &mut crate::session::WorldSession,
    map_id: u16,
    guid: wow_core::ObjectGuid,
    position: wow_core::Position,
    go_type: u8,
) {
    record_go_runtime(session, map_id, guid, guid.entry(), position, go_type);
}

pub(crate) fn record_go_questgiver(
    session: &mut crate::session::WorldSession,
    map_id: u16,
    guid: wow_core::ObjectGuid,
    entry: u32,
    position: wow_core::Position,
) {
    record_go_runtime(
        session,
        map_id,
        guid,
        entry,
        position,
        wow_entities::GAMEOBJECT_TYPE_QUESTGIVER as u8,
    );
}

pub(crate) fn record_go_runtime(
    session: &mut crate::session::WorldSession,
    map_id: u16,
    guid: wow_core::ObjectGuid,
    entry: u32,
    position: wow_core::Position,
    go_type: u8,
) {
    let (state, mut hub) = crate::session::split_world_entities_mut(session);
    state.record_represented_gameobject_runtime_state_like_cpp(
        &mut hub, map_id, guid, entry, position, go_type,
    )
}

pub(crate) async fn tick_active_cast(session: &mut crate::session::WorldSession) {
    let generators = session.id_generators_for_test_like_cpp();
    let creature_spawn_catalogs = session.creature_spawn_catalogs_for_test_like_cpp();
    wow_world_spell::tick_active_spell_cast_with_generator_like_cpp(
        session,
        generators.item.as_ref(),
        &creature_spawn_catalogs,
    )
    .await;
}

pub(crate) async fn cast_spell_pkt(
    session: &mut crate::session::WorldSession,
    pkt: wow_packet::WorldPacket,
) {
    let area_trigger_catalogs = session.area_trigger_catalogs_for_test_like_cpp();
    let creature_spawn_catalogs = session.creature_spawn_catalogs_for_test_like_cpp();
    let progression = session.progression_catalogs_for_test_like_cpp();
    let generators = session.id_generators_for_test_like_cpp();
    wow_world_spell::handle_cast_spell_with_catalogs_like_cpp(
        session,
        &area_trigger_catalogs,
        &creature_spawn_catalogs,
        &progression,
        &crate::session::SessionHandlerCatalogsLikeCpp::default().player_grid_loader,
        generators.item.as_ref(),
        pkt,
    )
    .await;
}

pub(crate) async fn self_res_pkt(
    session: &mut crate::session::WorldSession,
    pkt: wow_packet::WorldPacket,
) {
    let generators = session.id_generators_for_test_like_cpp();
    let creature_spawn_catalogs = session.creature_spawn_catalogs_for_test_like_cpp();
    wow_world_spell::handle_self_res_with_generator_like_cpp(
        session,
        generators.item.as_ref(),
        &creature_spawn_catalogs,
        pkt,
    )
    .await;
}

pub(crate) async fn exec_spell_click_plan(
    session: &mut crate::session::WorldSession,
    creature_guid: wow_core::ObjectGuid,
    plan: &crate::session::RepresentedSpellClickPlanLikeCpp,
) -> crate::session::RepresentedSpellClickExecutionOutcomeLikeCpp {
    let generators = session.id_generators_for_test_like_cpp();
    let creature_spawn_catalogs = session.creature_spawn_catalogs_for_test_like_cpp();
    wow_world_spell::execute_represented_spell_click_plan_with_generator_like_cpp(
        session,
        generators.item.as_ref(),
        &creature_spawn_catalogs,
        creature_guid,
        plan,
    )
    .await
}

pub(crate) fn apply_aura_mod(
    session: &mut crate::session::WorldSession,
    spell_id: i32,
    caster_guid: wow_core::ObjectGuid,
    effect: &wow_data::SpellEffectInfo,
    represented_effect: crate::session::RepresentedAuraEffectLikeCpp,
    duration_ms: u32,
) -> Result<(), &'static str> {
    <crate::session::WorldSession as wow_world_spell::AuraHostLikeCpp>::apply_represented_aura_modifier_like_cpp(
        session,
        spell_id,
        caster_guid,
        effect,
        represented_effect,
        duration_ms,
    )
}

pub(crate) fn search_spell_focus(
    session: &crate::session::WorldSession,
    focus_id: u32,
) -> Option<crate::session::RepresentedSpellFocusObjectLikeCpp> {
    let (state, hub) = crate::session::split_spell_state_ref(session);
    state.search_spell_focus_like_cpp(hub, focus_id)
}

pub(crate) fn publish_player_cast(
    session: &mut crate::session::WorldSession,
    command: wow_world_core::session::mailbox::SendPlayerSpellIfVisibleLikeCppCommand,
) {
    wow_world_spell::handle_player_cast_publication_like_cpp(session, command)
}

pub(crate) fn spell_click_plan(
    session: &crate::session::WorldSession,
    creature_guid: wow_core::ObjectGuid,
) -> crate::session::RepresentedSpellClickPlanLikeCpp {
    wow_world_spell::represented_handle_spell_click_plan_like_cpp(session, creature_guid)
}

pub(crate) fn spell_click_plan_seat(
    session: &crate::session::WorldSession,
    creature_guid: wow_core::ObjectGuid,
    seat_id: Option<i8>,
) -> crate::session::RepresentedSpellClickPlanLikeCpp {
    wow_world_spell::represented_handle_spell_click_plan_with_seat_like_cpp(
        session,
        creature_guid,
        seat_id,
    )
}

pub(crate) fn can_recv_creature_msg(
    session: &crate::session::WorldSession,
    guid: wow_core::ObjectGuid,
    creature: &wow_entities::Creature,
    required_3d: bool,
) -> bool {
    wow_world_entities::represented_can_receive_creature_message_to_set_like_cpp(
        session,
        guid,
        creature,
        required_3d,
    )
}

pub(crate) fn apply_creature_aura_prov(
    session: &mut crate::session::WorldSession,
    spell_id: i32,
    caster_guid: wow_core::ObjectGuid,
    target_guid: wow_core::ObjectGuid,
    effect_mask: u32,
    duration_ms: u32,
    provenance: wow_entities::AuraCastProvenanceLikeCpp,
) -> Result<(), &'static str> {
    wow_world_entities::apply_creature_aura_with_provenance_like_cpp(
        session,
        spell_id,
        caster_guid,
        target_guid,
        effect_mask,
        duration_ms,
        provenance,
    )
}

pub(crate) fn visible_gos_canonical(
    session: &crate::session::WorldSession,
    map_id: u16,
    position: &wow_core::Position,
    visibility_radius: f32,
) -> Option<Vec<wow_packet::packets::update::GameObjectCreateData>> {
    wow_world_entities::visible_gameobjects_from_canonical_map_like_cpp(
        session,
        map_id,
        position,
        visibility_radius,
    )
}

pub(crate) fn visible_world_creatures(
    session: &crate::session::WorldSession,
    map_id: u16,
    position: &wow_core::Position,
) -> Vec<wow_entities::Creature> {
    wow_world_entities::visible_world_creatures_from_map_like_cpp(session, map_id, position)
}

pub(crate) fn visible_creatures_canonical(
    session: &crate::session::WorldSession,
    map_id: u16,
    position: &wow_core::Position,
) -> Option<Vec<wow_entities::Creature>> {
    wow_world_entities::visible_creatures_from_canonical_map_like_cpp(session, map_id, position)
}

pub(crate) fn send_go_visual_despawn(session: &mut crate::session::WorldSession) -> usize {
    wow_world_entities::send_represented_gameobject_visual_despawn_from_last_update_like_cpp(
        session,
    )
}

pub(crate) async fn use_go_goober_preamble(
    session: &mut crate::session::WorldSession,
    gameobject_guid: wow_core::ObjectGuid,
    gameobject_entry: u32,
    gameobject_position: wow_core::Position,
    player_guid: wow_core::ObjectGuid,
    source: wow_entities::GooberUseSource,
) -> bool {
    let generators = session.id_generators_for_test_like_cpp();
    wow_world_entities::use_represented_gameobject_goober_preamble_with_generator_like_cpp(
        session,
        generators.item.as_ref(),
        gameobject_guid,
        gameobject_entry,
        gameobject_position,
        player_guid,
        source,
    )
    .await
}

pub(crate) fn broadcast_creature_pkt_vis(
    session: &crate::session::WorldSession,
    source_guid: wow_core::ObjectGuid,
    source_position: wow_core::Position,
    bytes: Vec<u8>,
) {
    let (state, hub) = crate::session::split_world_entities_ref(session);
    state.broadcast_creature_packet_from_position_to_visible_set_realm_like_cpp(
        hub,
        source_guid,
        source_position,
        bytes,
    )
}

pub(crate) fn use_go_spell_focus(
    session: &mut crate::session::WorldSession,
    gameobject_guid: wow_core::ObjectGuid,
    player_guid: wow_core::ObjectGuid,
    linked_trap_entry: u32,
) -> bool {
    session
        .world_entities
        .use_represented_gameobject_spell_focus_like_cpp(
            gameobject_guid,
            player_guid,
            linked_trap_entry,
        )
}

pub(crate) fn use_go_trap(
    session: &mut crate::session::WorldSession,
    gameobject_guid: wow_core::ObjectGuid,
    user_guid: wow_core::ObjectGuid,
    source: wow_entities::TrapUseSource,
) -> bool {
    session
        .world_entities
        .use_represented_gameobject_trap_like_cpp(gameobject_guid, user_guid, source)
}

pub(crate) fn tick_go_door_or_button(
    session: &mut crate::session::WorldSession,
    gameobject_guid: wow_core::ObjectGuid,
) -> bool {
    session
        .world_entities
        .tick_represented_gameobject_door_or_button_like_cpp(gameobject_guid)
}

pub(crate) fn use_go_door_or_button(
    session: &mut crate::session::WorldSession,
    gameobject_guid: wow_core::ObjectGuid,
    user_guid: wow_core::ObjectGuid,
    restore_time_ms: u32,
) -> bool {
    session
        .world_entities
        .use_represented_gameobject_door_or_button_like_cpp(
            gameobject_guid,
            user_guid,
            restore_time_ms,
        )
}
