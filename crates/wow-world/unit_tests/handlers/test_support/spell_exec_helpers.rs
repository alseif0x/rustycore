// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

#![cfg(test)]

use super::session_shim_helpers_4::creature_spawn_catalogs;
use crate::handlers::test_support::session_shim_helpers_12 as s12;
use wow_core::{ObjectGuid, Position};
use wow_entities::SpellCastMetadata;
use wow_packet::packets::spell::{SpellCastVisual, SpellTargetData};
use wow_world_spell::PlayerCastPublicationPhaseLikeCpp;

use crate::session::WorldSession;

pub(crate) async fn exec_spell(
    session: &mut WorldSession,
    spell_id: i32,
    target_guid: ObjectGuid,
) -> Result<(), &'static str> {
    exec_spell_visual(
        session,
        spell_id,
        target_guid,
        ObjectGuid::EMPTY,
        SpellCastVisual {
            spell_visual_id: 0,
            script_visual_id: 0,
        },
    )
    .await
}

pub(crate) async fn exec_spell_target(
    session: &mut WorldSession,
    spell_id: i32,
    target_guid: ObjectGuid,
    target_data: SpellTargetData,
) -> Result<(), &'static str> {
    exec_spell_vt(
        session,
        spell_id,
        target_guid,
        ObjectGuid::EMPTY,
        SpellCastVisual {
            spell_visual_id: 0,
            script_visual_id: 0,
        },
        target_data,
    )
    .await
}

pub(crate) async fn exec_spell_visual(
    session: &mut WorldSession,
    spell_id: i32,
    target_guid: ObjectGuid,
    cast_id: ObjectGuid,
    spell_visual: SpellCastVisual,
) -> Result<(), &'static str> {
    exec_spell_vt(
        session,
        spell_id,
        target_guid,
        cast_id,
        spell_visual,
        SpellTargetData {
            flags: 0x2,
            unit: target_guid,
            item: ObjectGuid::EMPTY,
            ..SpellTargetData::default()
        },
    )
    .await
}

pub(crate) async fn exec_spell_vt(
    session: &mut WorldSession,
    spell_id: i32,
    target_guid: ObjectGuid,
    cast_id: ObjectGuid,
    spell_visual: SpellCastVisual,
    target_data: SpellTargetData,
) -> Result<(), &'static str> {
    let generators = s12::id_gens(&session);
    let creature_spawn_catalogs = creature_spawn_catalogs(&session);
    wow_world_spell::execute_spell_with_visual_and_target_data_and_generator_like_cpp(
        session,
        generators.item.as_ref(),
        &creature_spawn_catalogs,
        spell_id,
        target_guid,
        cast_id,
        spell_visual,
        target_data,
    )
    .await
}

pub(crate) async fn exec_spell_vtm(
    session: &mut WorldSession,
    spell_id: i32,
    target_guid: ObjectGuid,
    cast_id: ObjectGuid,
    spell_visual: SpellCastVisual,
    target_data: SpellTargetData,
    metadata: SpellCastMetadata,
) -> Result<(), &'static str> {
    let generators = s12::id_gens(&session);
    let creature_spawn_catalogs = creature_spawn_catalogs(&session);
    wow_world_spell::execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        session,
        generators.item.as_ref(),
        &creature_spawn_catalogs,
        spell_id,
        target_guid,
        cast_id,
        spell_visual,
        target_data,
        metadata,
    )
    .await
}

pub(crate) fn transport_dest_world_pos(
    session: &WorldSession,
    transport_guid: ObjectGuid,
    transport_offset: Position,
) -> Option<Position> {
    wow_world_spell::represented_transport_destination_world_position_like_cpp(
        session,
        transport_guid,
        transport_offset,
    )
}

pub(crate) fn sync_creature_threat(
    session: &mut WorldSession,
    creature_guid: ObjectGuid,
    attacker_guid: ObjectGuid,
    threat_value: f32,
) {
    wow_world_spell::sync_represented_creature_threat_to_canonical_like_cpp(
        session,
        creature_guid,
        attacker_guid,
        threat_value,
    )
}

pub(crate) fn apply_modify_charges(
    session: &mut WorldSession,
    damage: i32,
    charge_category_id: i32,
    target_guid: ObjectGuid,
) -> u32 {
    wow_world_spell::apply_modify_spell_charges_effect_like_cpp(
        session,
        damage,
        charge_category_id,
        target_guid,
    )
}

pub(crate) fn player_cast_pub(
    session: &WorldSession,
    spell: &wow_data::SpellInfo,
    metadata: &SpellCastMetadata,
    phase: PlayerCastPublicationPhaseLikeCpp,
) -> (wow_packet::packets::spell::SpellCastData, u32) {
    wow_world_spell::player_cast_publication_like_cpp(session, spell, metadata, phase)
}

pub(crate) fn publish_cast_frame(
    session: &mut WorldSession,
    metadata: SpellCastMetadata,
    bytes: Vec<u8>,
) {
    wow_world_spell::publish_player_cast_frame_like_cpp(session, metadata, bytes)
}

pub(crate) fn take_power(
    session: &mut WorldSession,
    spell_info: &wow_data::SpellInfo,
    cast_id: ObjectGuid,
    visual: &SpellCastVisual,
) -> bool {
    wow_world_spell::take_spell_power_like_cpp(
        session,
        spell_info,
        cast_id,
        spell_info.spell_id,
        visual,
    )
}
