// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Shared effect-route admission for represented spell execution.

use super::SpellExecutionHostLikeCpp;
use wow_core::ObjectGuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SpellEffectExecutionRouteLikeCpp {
    Direct,
    PostGo,
    ApplyAura,
    SourceInert,
    Unavailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct SpellEffectRouteContextLikeCpp {
    pub player_guid: ObjectGuid,
    pub target_guid: ObjectGuid,
    pub selected_aura_constructor: bool,
    pub spell_has_no_unrepresented_runtime_hooks: bool,
    pub has_registered_spell_script: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct SelectedAuraExecutionRoutesLikeCpp {
    pub player_resurrection_sickness: bool,
    pub server_triggered_resurrection_sickness: bool,
    pub server_triggered_player_ghost_wisp: bool,
}

impl SelectedAuraExecutionRoutesLikeCpp {
    pub fn selected_effects(self) -> bool {
        self.player_resurrection_sickness || self.server_triggered_player_ghost_wisp
    }

    pub fn selected_full_server_aura(self) -> bool {
        self.server_triggered_resurrection_sickness || self.server_triggered_player_ghost_wisp
    }
}

pub(super) fn selected_aura_execution_routes_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &H,
    spell_id: i32,
    player_guid: ObjectGuid,
    target_guid: ObjectGuid,
    caster_guid: ObjectGuid,
    metadata: wow_entities::SpellCastMetadata,
) -> SelectedAuraExecutionRoutesLikeCpp {
    let player_resurrection_sickness = target_guid == player_guid
        && caster_guid == player_guid
        && super::resurrection_sickness::is_resurrection_sickness_spell(host, spell_id);
    let full_mask_trigger =
        metadata.trigger_cast_flags_like_cpp == wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;
    SelectedAuraExecutionRoutesLikeCpp {
        player_resurrection_sickness,
        server_triggered_resurrection_sickness: !metadata.from_client
            && full_mask_trigger
            && player_resurrection_sickness,
        server_triggered_player_ghost_wisp: super::resurrection_auras::is_selected_self_cast(
            host,
            spell_id,
            target_guid,
            caster_guid,
            metadata.from_client,
            full_mask_trigger,
        ),
    }
}

fn is_direct_spell_effect_like_cpp(effect: u32) -> bool {
    use wow_data::spell::spell_effect_types as effect_types;

    matches!(
        effect,
        effect_types::SPELL_EFFECT_INSTAKILL
            | super::resurrection_offer::SPELL_EFFECT_RESURRECT
            | super::resurrection_offer::SPELL_EFFECT_RESURRECT_NEW
            | super::resurrection_offer::SPELL_EFFECT_RESURRECT_WITH_AURA
            | effect_types::SPELL_EFFECT_HEAL
            | effect_types::SPELL_EFFECT_HEAL_MECHANICAL
            | effect_types::SPELL_EFFECT_HEAL_MAX_HEALTH
            | effect_types::SPELL_EFFECT_HEAL_PCT
            | effect_types::SPELL_EFFECT_ADD_EXTRA_ATTACKS
            | effect_types::SPELL_EFFECT_INEBRIATE
            | effect_types::SPELL_EFFECT_REPUTATION
            | effect_types::SPELL_EFFECT_POWER_DRAIN
            | effect_types::SPELL_EFFECT_ENERGIZE
            | effect_types::SPELL_EFFECT_ENERGIZE_PCT
            | effect_types::SPELL_EFFECT_POWER_BURN
            | effect_types::SPELL_EFFECT_HEALTH_LEECH
            | effect_types::SPELL_EFFECT_DUAL_WIELD
            | effect_types::SPELL_EFFECT_TITAN_GRIP
            | effect_types::SPELL_EFFECT_PARRY
            | effect_types::SPELL_EFFECT_BLOCK
            | effect_types::SPELL_EFFECT_PROFICIENCY
            | effect_types::SPELL_EFFECT_DURABILITY_DAMAGE
            | effect_types::SPELL_EFFECT_DURABILITY_DAMAGE_PCT
            | effect_types::SPELL_EFFECT_GIVE_HONOR
            | effect_types::SPELL_EFFECT_THREAT
            | effect_types::SPELL_EFFECT_DISTRACT
            | effect_types::SPELL_EFFECT_MODIFY_THREAT_PERCENT
            | effect_types::SPELL_EFFECT_ATTACK_ME
            | effect_types::SPELL_EFFECT_MODIFY_COOLDOWN
            | effect_types::SPELL_EFFECT_MODIFY_CHARGES
            | effect_types::SPELL_EFFECT_SANCTUARY
            | effect_types::SPELL_EFFECT_SELF_RESURRECT
            | effect_types::SPELL_EFFECT_STUCK
            | effect_types::SPELL_EFFECT_PLAY_MOVIE
            | effect_types::SPELL_EFFECT_DUEL
            | effect_types::SPELL_EFFECT_DISMISS_PET
            | effect_types::SPELL_EFFECT_FORCE_DESELECT
            | effect_types::SPELL_EFFECT_CHANGE_RAID_MARKER
            | effect_types::SPELL_EFFECT_LEARN_SPELL
            | effect_types::SPELL_EFFECT_LEARN_TRANSMOG_SET
            | effect_types::SPELL_EFFECT_UPGRADE_HEIRLOOM
            | effect_types::SPELL_EFFECT_UNCAGE_BATTLEPET
            | effect_types::SPELL_EFFECT_GRANT_BATTLEPET_LEVEL
            | effect_types::SPELL_EFFECT_GRANT_BATTLEPET_EXPERIENCE
            | effect_types::SPELL_EFFECT_CHANGE_BATTLEPET_QUALITY
            | effect_types::SPELL_EFFECT_PULL
            | effect_types::SPELL_EFFECT_LEARN_TRANSMOG_ILLUSION
            | effect_types::SPELL_EFFECT_TRADE_SKILL
            | effect_types::SPELL_EFFECT_QUEST_COMPLETE
            | effect_types::SPELL_EFFECT_KILL_CREDIT
            | effect_types::SPELL_EFFECT_KILL_CREDIT2
            | effect_types::SPELL_EFFECT_SCHOOL_DAMAGE
            | effect_types::SPELL_EFFECT_ENVIRONMENTAL_DAMAGE
            | effect_types::SPELL_EFFECT_PERSISTENT_AREA_AURA
            | effect_types::SPELL_EFFECT_DISPEL
            | effect_types::SPELL_EFFECT_WEAPON_DAMAGE_NOSCHOOL
            | effect_types::SPELL_EFFECT_WEAPON_PERCENT_DAMAGE
            | effect_types::SPELL_EFFECT_WEAPON_DAMAGE
            | effect_types::SPELL_EFFECT_NORMALIZED_WEAPON_DMG
            | effect_types::SPELL_EFFECT_INTERRUPT_CAST
            | effect_types::SPELL_EFFECT_TRIGGER_MISSILE
            | effect_types::SPELL_EFFECT_TRIGGER_SPELL
            | effect_types::SPELL_EFFECT_TRIGGER_SPELL_WITH_VALUE
            | effect_types::SPELL_EFFECT_DISPEL_MECHANIC
            | effect_types::SPELL_EFFECT_DESTROY_ALL_TOTEMS
            | effect_types::SPELL_EFFECT_PLAY_SOUND
            | effect_types::SPELL_EFFECT_PLAY_MUSIC
            | effect_types::SPELL_EFFECT_DISCOVER_TAXI
            | effect_types::SPELL_EFFECT_TALENT_SPEC_COUNT
            | effect_types::SPELL_EFFECT_TALENT_SPEC_SELECT
            | effect_types::SPELL_EFFECT_REMOVE_AURA
            | effect_types::SPELL_EFFECT_DAMAGE_FROM_MAX_HEALTH_PCT
            | effect_types::SPELL_EFFECT_TELEPORT_UNITS_FACE_CASTER
            | effect_types::SPELL_EFFECT_UNTRAIN_TALENTS
            | effect_types::SPELL_EFFECT_SPIRIT_HEAL
            | effect_types::SPELL_EFFECT_PULL_TOWARDS
            | effect_types::SPELL_EFFECT_STEAL_BENEFICIAL_BUFF
            | effect_types::SPELL_EFFECT_UNLEARN_SPECIALIZATION
            | effect_types::SPELL_EFFECT_CLEAR_QUEST
            | effect_types::SPELL_EFFECT_FORCE_CAST
            | effect_types::SPELL_EFFECT_FORCE_CAST_WITH_VALUE
            | effect_types::SPELL_EFFECT_PULL_TOWARDS_DEST
            | effect_types::SPELL_EFFECT_QUEST_FAIL
            | effect_types::SPELL_EFFECT_ALLOW_RENAME_PET
            | effect_types::SPELL_EFFECT_FORCE_CAST_2
            | effect_types::SPELL_EFFECT_CREATE_ITEM
            | effect_types::SPELL_EFFECT_OPEN_LOCK
            | effect_types::SPELL_EFFECT_ENCHANT_ITEM
            | effect_types::SPELL_EFFECT_ENCHANT_ITEM_TEMPORARY
            | effect_types::SPELL_EFFECT_ENCHANT_HELD_ITEM
            | effect_types::SPELL_EFFECT_DISENCHANT
            | effect_types::SPELL_EFFECT_PROSPECTING
            | effect_types::SPELL_EFFECT_ENCHANT_ITEM_PRISMATIC
            | effect_types::SPELL_EFFECT_CREATE_LOOT
            | effect_types::SPELL_EFFECT_MILLING
            | effect_types::SPELL_EFFECT_GIVE_CURRENCY
            | effect_types::SPELL_EFFECT_DESTROY_ITEM
            | effect_types::SPELL_EFFECT_SKILL_STEP
            | effect_types::SPELL_EFFECT_LEARN_PET_SPELL
            | effect_types::SPELL_EFFECT_PICKPOCKET
            | effect_types::SPELL_EFFECT_SKINNING
            | effect_types::SPELL_EFFECT_FEED_PET
            | effect_types::SPELL_EFFECT_RESURRECT_PET
            | effect_types::SPELL_EFFECT_SKILL
            | effect_types::SPELL_EFFECT_SEND_TAXI
            | effect_types::SPELL_EFFECT_TAME_CREATURE
            | effect_types::SPELL_EFFECT_SUMMON_PET
            | effect_types::SPELL_EFFECT_SEND_EVENT
            | effect_types::SPELL_EFFECT_ACTIVATE_OBJECT
            | effect_types::SPELL_EFFECT_REDIRECT_THREAT
            | effect_types::SPELL_EFFECT_ACTIVATE_RUNE
            | effect_types::SPELL_EFFECT_QUEST_START
            | effect_types::SPELL_EFFECT_CREATE_TAMED_PET
            | effect_types::SPELL_EFFECT_TRIGGER_MISSILE_SPELL_WITH_VALUE
            | effect_types::SPELL_EFFECT_TRIGGER_SPELL_2
            | effect_types::SPELL_EFFECT_CHARGE
            | effect_types::SPELL_EFFECT_CHARGE_DEST
            | effect_types::SPELL_EFFECT_KNOCK_BACK
            | effect_types::SPELL_EFFECT_KNOCK_BACK_DEST
            | effect_types::SPELL_EFFECT_LEAP
            | effect_types::SPELL_EFFECT_LEAP_BACK
            | effect_types::SPELL_EFFECT_JUMP
            | effect_types::SPELL_EFFECT_JUMP_DEST
            | effect_types::SPELL_EFFECT_JUMP_DEST_2
            | effect_types::SPELL_EFFECT_SUMMON
            | effect_types::SPELL_EFFECT_APPLY_GLYPH
            | effect_types::SPELL_EFFECT_ADD_COMBO_POINTS
            | effect_types::SPELL_EFFECT_GAMEOBJECT_DAMAGE
            | effect_types::SPELL_EFFECT_GAMEOBJECT_REPAIR
            | effect_types::SPELL_EFFECT_GAMEOBJECT_SET_DESTRUCTION_STATE
            | effect_types::SPELL_EFFECT_SUMMON_PERSONAL_GAMEOBJECT
            | effect_types::SPELL_EFFECT_SANCTUARY_2
            | effect_types::SPELL_EFFECT_REMOVE_AURA_2
            | effect_types::SPELL_EFFECT_SUMMON_PLAYER
            | effect_types::SPELL_EFFECT_TELEPORT_GRAVEYARD
            | effect_types::SPELL_EFFECT_CREATE_AREATRIGGER
            | effect_types::SPELL_EFFECT_REMOVE_TALENT
            | effect_types::SPELL_EFFECT_GIVE_EXPERIENCE
            | effect_types::SPELL_EFFECT_GIVE_RESTED_EXPERIENCE_BONUS
            | effect_types::SPELL_EFFECT_MODIFY_AURA_STACKS
            | effect_types::SPELL_EFFECT_MODIFY_COOLDOWNS
            | effect_types::SPELL_EFFECT_UPDATE_PLAYER_PHASE
            | effect_types::SPELL_EFFECT_UPDATE_ZONE_AURAS_AND_PHASES
            | effect_types::SPELL_EFFECT_HEAL_BATTLEPET_PCT
            | effect_types::SPELL_EFFECT_ENABLE_BATTLE_PETS
            | effect_types::SPELL_EFFECT_REMOVE_AURA_BY_SPELL_LABEL
            | effect_types::SPELL_EFFECT_APPLY_ENCHANT_ILLUSION
            | effect_types::SPELL_EFFECT_SEND_CHAT_MESSAGE
            | effect_types::SPELL_EFFECT_MODIFY_COOLDOWNS_BY_CATEGORY
            | effect_types::SPELL_EFFECT_CREATE_RANDOM_ITEM
            | effect_types::SPELL_EFFECT_RECHARGE_ITEM
            | effect_types::SPELL_EFFECT_CAST_BUTTON
            | effect_types::SPELL_EFFECT_SKIN_PLAYER_CORPSE
            | effect_types::SPELL_EFFECT_SUMMON_RAF_FRIEND
            | effect_types::SPELL_EFFECT_UNLOCK_GUILD_VAULT_TAB
            | effect_types::SPELL_EFFECT_LAUNCH_QUEST_CHOICE
            | effect_types::SPELL_EFFECT_CREATE_HEIRLOOM_ITEM
            | effect_types::SPELL_EFFECT_SUMMON_CHANGE_ITEM
            | effect_types::SPELL_EFFECT_TRANS_DOOR
            | effect_types::SPELL_EFFECT_PLAY_SCENE_SCRIPT_PACKAGE
            | effect_types::SPELL_EFFECT_CREATE_SCENE_OBJECT
            | effect_types::SPELL_EFFECT_PLAY_SCENE
            | effect_types::SPELL_EFFECT_CREATE_CONVERSATION
            | effect_types::SPELL_EFFECT_JUMP_CHARGE
            | effect_types::SPELL_EFFECT_CREATE_PRIVATE_CONVERSATION
            | effect_types::SPELL_EFFECT_CREATE_PERSONAL_SCENE_OBJECT
            | effect_types::SPELL_EFFECT_CREATE_TRAIT_TREE_CONFIG
            | effect_types::SPELL_EFFECT_CHANGE_ACTIVE_COMBAT_TRAIT_CONFIG
    )
}

pub(super) fn is_explicitly_handled_player_aura_like_cpp(
    effect: &wow_data::SpellEffectInfo,
) -> bool {
    use wow_data::spell::aura_types as aura;

    effect.is_mounted_aura_like_cpp()
        || effect.is_provide_spell_focus_aura_like_cpp()
        || effect.is_battle_pet_xp_pct_aura_like_cpp()
        || matches!(
            effect.effect_aura,
            aura::SPELL_AURA_MOD_DETECT_RANGE
                | aura::SPELL_AURA_MOD_DETECTED_RANGE
                | aura::SPELL_AURA_MOD_RESTED_XP_CONSUMPTION
                | aura::SPELL_AURA_MOD_TAUNT
                | aura::SPELL_AURA_MOD_SCALE
                | aura::SPELL_AURA_MOD_SPEED_NO_CONTROL
                | aura::SPELL_AURA_MOD_INCREASE_SPEED
                | aura::SPELL_AURA_MOD_INCREASE_SWIM_SPEED
                | aura::SPELL_AURA_MOD_DECREASE_SPEED
                | aura::SPELL_AURA_USE_NORMAL_MOVEMENT_SPEED
                | aura::SPELL_AURA_MOD_MINIMUM_SPEED
                | aura::SPELL_AURA_MOD_MINIMUM_SPEED_RATE
                | aura::SPELL_AURA_MOD_SPEED_ALWAYS
                | aura::SPELL_AURA_MOD_SPEED_NOT_STACK
                | aura::SPELL_AURA_MOD_INCREASE_MOUNTED_SPEED
                | aura::SPELL_AURA_MOD_MOUNTED_SPEED_ALWAYS
                | aura::SPELL_AURA_MOD_MOUNTED_SPEED_NOT_STACK
                | aura::SPELL_AURA_MOD_INCREASE_MOUNTED_FLIGHT_SPEED
                | aura::SPELL_AURA_FLY
                | aura::SPELL_AURA_MOD_INCREASE_FLIGHT_SPEED
                | aura::SPELL_AURA_MOD_INCREASE_VEHICLE_FLIGHT_SPEED
                | aura::SPELL_AURA_MOD_MOUNTED_FLIGHT_SPEED_ALWAYS
                | aura::SPELL_AURA_MOD_FLIGHT_SPEED_NOT_STACK
        )
}

pub(super) fn classify_spell_effect_route_like_cpp(
    spell_info: &wow_data::SpellInfo,
    effect_type: u32,
    effect_index: Option<u32>,
    context: SpellEffectRouteContextLikeCpp,
) -> SpellEffectExecutionRouteLikeCpp {
    use wow_data::spell::spell_effect_types as effect_types;

    // Source NULL/Unused and the source-disabled handlers are legitimate
    // no-ops. Keep this ahead of every other route, and never classify DUMMY
    // as inert: its C++ path invokes scripts.
    if effect_types::is_cpp_null_or_unused_noop(effect_type) {
        return SpellEffectExecutionRouteLikeCpp::SourceInert;
    }
    if is_direct_spell_effect_like_cpp(effect_type) {
        return SpellEffectExecutionRouteLikeCpp::Direct;
    }
    if super::post_spell_go::is_post_spell_go_effect_type_like_cpp(effect_type) {
        return SpellEffectExecutionRouteLikeCpp::PostGo;
    }
    // Spell::EffectScriptEffect reaches ScriptsStart for 8690/index 1. It is
    // inert only when the complete runtime authority proves no hook exists.
    if spell_info.spell_id == 8690
        && effect_type == 77
        && effect_index == Some(1)
        && context.spell_has_no_unrepresented_runtime_hooks
        && !context.has_registered_spell_script
    {
        return SpellEffectExecutionRouteLikeCpp::SourceInert;
    }
    if (effect_type == effect_types::SPELL_EFFECT_DUMMY
        || effect_type == effect_types::SPELL_EFFECT_SCRIPT_EFFECT)
        && context.has_registered_spell_script
    {
        return SpellEffectExecutionRouteLikeCpp::Direct;
    }
    if effect_types::is_unit_area_aura_effect_like_cpp(effect_type) {
        return SpellEffectExecutionRouteLikeCpp::ApplyAura;
    }
    if effect_type != effect_types::SPELL_EFFECT_APPLY_AURA {
        return SpellEffectExecutionRouteLikeCpp::Unavailable;
    }

    if context.selected_aura_constructor
        || (context.target_guid != context.player_guid
            && context.target_guid.is_creature_or_vehicle())
        || spell_info.effects().is_empty()
    {
        return SpellEffectExecutionRouteLikeCpp::ApplyAura;
    }

    let aura_row = effect_index.and_then(|index| {
        spell_info.effects().iter().find(|candidate| {
            candidate.effect_index == index
                && candidate.effect == effect_types::SPELL_EFFECT_APPLY_AURA
        })
    });
    if aura_row.is_some_and(is_explicitly_handled_player_aura_like_cpp) {
        return SpellEffectExecutionRouteLikeCpp::ApplyAura;
    }

    let apply_aura_rows = spell_info
        .effects()
        .iter()
        .filter(|candidate| candidate.effect == effect_types::SPELL_EFFECT_APPLY_AURA)
        .count();

    if apply_aura_rows >= 1 {
        SpellEffectExecutionRouteLikeCpp::ApplyAura
    } else {
        SpellEffectExecutionRouteLikeCpp::Unavailable
    }
}

fn route_context(
    player_guid: ObjectGuid,
    target_guid: ObjectGuid,
    selected_aura_constructor: bool,
    spell_has_no_unrepresented_runtime_hooks: bool,
    has_registered_spell_script: bool,
) -> SpellEffectRouteContextLikeCpp {
    SpellEffectRouteContextLikeCpp {
        player_guid,
        target_guid,
        selected_aura_constructor,
        spell_has_no_unrepresented_runtime_hooks,
        has_registered_spell_script,
    }
}

#[cfg(test)]
pub(crate) fn validate_spell_effect_routes_like_cpp(
    spell_info: &wow_data::SpellInfo,
    primary_effect_type: u32,
    player_guid: ObjectGuid,
    target_guid: ObjectGuid,
    selected_aura_constructor: bool,
    spell_has_no_unrepresented_runtime_hooks: bool,
) -> Result<(), &'static str> {
    validate_spell_effect_routes_with_script_like_cpp(
        spell_info,
        primary_effect_type,
        player_guid,
        target_guid,
        selected_aura_constructor,
        spell_has_no_unrepresented_runtime_hooks,
        false,
    )
}

pub(crate) fn validate_spell_effect_routes_with_script_like_cpp(
    spell_info: &wow_data::SpellInfo,
    primary_effect_type: u32,
    player_guid: ObjectGuid,
    target_guid: ObjectGuid,
    selected_aura_constructor: bool,
    spell_has_no_unrepresented_runtime_hooks: bool,
    has_registered_spell_script: bool,
) -> Result<(), &'static str> {
    let context = route_context(
        player_guid,
        target_guid,
        selected_aura_constructor,
        spell_has_no_unrepresented_runtime_hooks,
        has_registered_spell_script,
    );
    if spell_info.effects().is_empty() {
        if primary_effect_type != 0
            && classify_spell_effect_route_like_cpp(spell_info, primary_effect_type, None, context)
                == SpellEffectExecutionRouteLikeCpp::Unavailable
        {
            if spell_info.spell_id == 8690
                && std::env::var_os("RUSTYCORE_DEATH_TIMER_TRACE").is_some()
            {
                tracing::info!(
                    spell_id = spell_info.spell_id,
                    rejection = "empty_effects",
                    primary_effect_type,
                    primary_index = ?Option::<u32>::None,
                    effect_type = primary_effect_type,
                    effect_index = ?Option::<u32>::None,
                    effects_len = spell_info.effects().len(),
                    spell_has_no_unrepresented_runtime_hooks =
                        context.spell_has_no_unrepresented_runtime_hooks,
                    "RUST_STUCK unimplemented_effect"
                );
            }
            return Err("normal cast contains an unimplemented spell effect");
        }
        return Ok(());
    }

    for effect in spell_info
        .effects()
        .iter()
        .filter(|effect| effect.effect != 0)
    {
        if classify_spell_effect_route_like_cpp(
            spell_info,
            effect.effect,
            Some(effect.effect_index),
            context,
        ) == SpellEffectExecutionRouteLikeCpp::Unavailable
        {
            if spell_info.spell_id == 8690
                && std::env::var_os("RUSTYCORE_DEATH_TIMER_TRACE").is_some()
            {
                tracing::info!(
                    spell_id = spell_info.spell_id,
                    rejection = "row_loop",
                    primary_effect_type,
                    primary_index = ?Option::<u32>::None,
                    effect_type = effect.effect,
                    effect_index = effect.effect_index,
                    effects_len = spell_info.effects().len(),
                    spell_has_no_unrepresented_runtime_hooks =
                        context.spell_has_no_unrepresented_runtime_hooks,
                    "RUST_STUCK unimplemented_effect"
                );
            }
            return Err("normal cast contains an unimplemented spell effect");
        }
    }

    if primary_effect_type != 0 {
        let primary_index = spell_info
            .effects()
            .iter()
            .find(|effect| effect.effect == primary_effect_type)
            .map(|effect| effect.effect_index);
        if classify_spell_effect_route_like_cpp(
            spell_info,
            primary_effect_type,
            primary_index,
            context,
        ) == SpellEffectExecutionRouteLikeCpp::Unavailable
        {
            if spell_info.spell_id == 8690
                && std::env::var_os("RUSTYCORE_DEATH_TIMER_TRACE").is_some()
            {
                tracing::info!(
                    spell_id = spell_info.spell_id,
                    rejection = "primary_fallback",
                    primary_effect_type,
                    ?primary_index,
                    effect_type = primary_effect_type,
                    effect_index = ?primary_index,
                    effects_len = spell_info.effects().len(),
                    spell_has_no_unrepresented_runtime_hooks =
                        context.spell_has_no_unrepresented_runtime_hooks,
                    "RUST_STUCK unimplemented_effect"
                );
            }
            return Err("normal cast contains an unimplemented primary spell effect");
        }
    }
    Ok(())
}

pub fn validate_server_normal_spell_execution_availability_like_cpp<
    H: SpellExecutionHostLikeCpp,
>(
    host: &H,
    spell_info: &wow_data::SpellInfo,
    target_guid: ObjectGuid,
    metadata: wow_entities::SpellCastMetadata,
) -> Result<(), &'static str> {
    let player_guid = host.player_guid().ok_or("No player GUID")?;
    let caster_guid = metadata.caster_guid_override.unwrap_or(player_guid);
    let selected_routes = selected_aura_execution_routes_like_cpp(
        host,
        spell_info.spell_id,
        player_guid,
        target_guid,
        caster_guid,
        metadata,
    );
    let spell_has_no_unrepresented_runtime_hooks = u32::try_from(spell_info.spell_id)
        .is_ok_and(|spell_id| host.spell_has_no_unrepresented_runtime_hooks_like_cpp(spell_id));
    let has_registered_spell_script = u32::try_from(spell_info.spell_id).is_ok_and(|sid| {
        crate::spell_scripts::has_registered_spell_script_like_cpp(
            host.hub_ref()
                .catalogs
                .spell_catalogs
                .spell_script_names_store_like_cpp()
                .map(AsRef::as_ref),
            sid,
        )
    });
    validate_spell_effect_routes_with_script_like_cpp(
        spell_info,
        spell_info.effect_type,
        player_guid,
        target_guid,
        selected_routes.selected_effects(),
        spell_has_no_unrepresented_runtime_hooks,
        has_registered_spell_script,
    )
}

/// Dispatch live vehicle boarding (`SPELL_AURA_CONTROL_VEHICLE = 236`) and
/// Mind Control / Possess / Charm (`MOD_POSSESS = 2`, `MOD_CHARM = 6`,
/// `AOE_CHARM = 177`, `MOD_POSSESS_PET = 378`) side effects after a spell aura
/// application (`SpellAuraEffects.cpp:3010-3154`).
pub(super) fn apply_vehicle_and_charm_aura_side_effects_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &H,
    spell_info: &wow_data::SpellInfo,
    aura_caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    effect_mask: u32,
) {
    use wow_data::spell::{aura_types, spell_effect_types};

    let hub = host.hub_ref();
    let spell_store = hub.catalogs.spell_store().map(AsRef::as_ref);
    let vehicle_store = hub.catalogs.vehicle_store.as_deref();
    let vehicle_seat_store = hub.catalogs.vehicle_seat_store.as_deref();

    for effect in spell_info.effects() {
        if effect.effect != spell_effect_types::SPELL_EFFECT_APPLY_AURA {
            continue;
        }
        let Some(bit) = 1u32.checked_shl(effect.effect_index) else {
            continue;
        };
        if effect_mask & bit == 0 {
            continue;
        }
        match effect.effect_aura {
            aura_types::SPELL_AURA_BIND_SIGHT => {
                if aura_caster_guid.is_player() {
                    let _ = wow_world_entities::apply_bind_sight_viewpoint_from_core_like_cpp(
                        host.core(),
                        aura_caster_guid,
                        target_guid,
                    );
                }
            }
            aura_types::SPELL_AURA_CONTROL_VEHICLE => {
                // C++ `HandleAuraControlVehicle` (`SpellAuraEffects.cpp:3129`):
                // `caster->_EnterVehicle(target->GetVehicleKit(), GetAmount() - 1, aurApp)`.
                let seat_id = (effect.effect_base_points - 1).clamp(-1, 7) as i8;
                let _ = wow_world_entities::enter_vehicle_from_core_like_cpp(
                    host.core(),
                    spell_store,
                    vehicle_store,
                    vehicle_seat_store,
                    aura_caster_guid,
                    target_guid,
                    seat_id,
                );
            }
            aura_types::SPELL_AURA_MOD_POSSESS
            | aura_types::SPELL_AURA_MOD_CHARM
            | aura_types::SPELL_AURA_AOE_CHARM => {
                let _ = wow_world_entities::apply_charm_or_possess_aura_from_core_like_cpp(
                    host.core(),
                    spell_store,
                    effect.effect_aura,
                    aura_caster_guid,
                    target_guid,
                );
            }
            aura_types::SPELL_AURA_MOD_POSSESS_PET => {
                let pet_target = if target_guid.is_pet() {
                    target_guid
                } else {
                    host.core()
                        .with_owned_player_like_cpp(|p| p.unit().subsystems().control.pet_guid())
                        .unwrap_or(ObjectGuid::EMPTY)
                };
                if !pet_target.is_empty() {
                    let _ = wow_world_entities::apply_charm_or_possess_aura_from_core_like_cpp(
                        host.core(),
                        spell_store,
                        effect.effect_aura,
                        aura_caster_guid,
                        pet_target,
                    );
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
#[path = "../../unit_tests/execution_session/execution_support.rs"]
mod tests;
