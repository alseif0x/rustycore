// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! C++ 3.4.3 `Unit::GetModelForForm` (`Unit.cpp:11763-11867`), `SetDisplayId` /
//! `RestoreDisplayId` on shapeshift transitions (`SpellAuraEffects.cpp:1844-1896`),
//! VALUES broadcast (`DisplayID`, `ShapeshiftForm`) to self + visible peers outside
//! locks, and `MoveSetCollisionHeight`.

use wow_constants::Team;
use wow_data::SpellShapeshiftFormStore;
use wow_entities::{
    AuraSubsystem, PlayerValuesUpdate, UNIT_DATA_DISPLAY_ID_BIT, UNIT_DATA_SHAPESHIFT_FORM_BIT,
    UnitDataUpdate, UnitDataValues, UpdateMask,
};
use wow_world_spell::RepresentedShapeshiftMutationLikeCpp;

use super::AuraRemovalCxLikeCpp;

const SPELL_HARDCODED_BEAR_FORM: i32 = 7_090;
const SPELL_HARDCODED_ROC_FORM: i32 = 35_200;
const SPELL_MOONKIN_FORM: i32 = 24_858;
const SPELL_GLYPH_OF_STARS: u32 = 114_301;
const SPELL_GLYPH_OF_SPECTRAL_WOLF: u32 = 58_135;
const FORM_GHOST_WOLF_LIKE_CPP: u32 = 16;

fn aura_snapshot_has_spell(snapshot: &AuraSubsystem, spell_id: u32) -> bool {
    snapshot.has_aura_spell_like_cpp(spell_id)
        || snapshot
            .runtime_applications_like_cpp()
            .values()
            .any(|aura| u32::try_from(aura.spell_id).ok() == Some(spell_id))
}

/// C++ `Unit::GetModelForForm` (`Unit.cpp:11763-11867`):
/// resolves hardcoded spells, Glyph of Stars / Glyph of Spectral Wolf, and
/// `SpellShapeshiftForm.db2` `CreatureDisplayID[0..2]` (Alliance `[0]`, Horde `[1]`
/// falling back to `[0]` when `0`).
pub(super) fn resolve_form_model_like_cpp(
    form_store: Option<&SpellShapeshiftFormStore>,
    form: u32,
    spell_id: i32,
    race: u8,
    auras: &AuraSubsystem,
) -> Option<u32> {
    if spell_id == SPELL_HARDCODED_BEAR_FORM {
        return Some(29_414);
    }
    if spell_id == SPELL_HARDCODED_ROC_FORM {
        return Some(4_877);
    }
    if spell_id == SPELL_MOONKIN_FORM && aura_snapshot_has_spell(auras, SPELL_GLYPH_OF_STARS) {
        return None;
    }
    if form == FORM_GHOST_WOLF_LIKE_CPP
        && aura_snapshot_has_spell(auras, SPELL_GLYPH_OF_SPECTRAL_WOLF)
    {
        return Some(60_247);
    }
    let entry = form_store?.get(form)?;
    let team = wow_world_core::session::player_team_for_race_cpp(race);
    let model_index = if team == Team::Horde { 1 } else { 0 };
    let model = entry.creature_display_id[model_index];
    if model == 0 && team == Team::Horde {
        (entry.creature_display_id[0] != 0).then_some(entry.creature_display_id[0])
    } else {
        (model != 0).then_some(model)
    }
}

impl AuraRemovalCxLikeCpp<'_> {
    /// Update player `DisplayID` (`SetDisplayId` / `RestoreDisplayId`), broadcast
    /// `UpdateObject` VALUES (`ShapeshiftForm` + `DisplayID` when changed) to self
    /// and visible peers outside locks, and emit `MoveSetCollisionHeight`
    /// (`SpellAuraEffects.cpp:1844-1896`).
    pub(super) fn sync_shapeshift_display_and_collision_like_cpp(
        &mut self,
        mutation: RepresentedShapeshiftMutationLikeCpp,
        mutated_spell_id: i32,
    ) {
        let Some(player_guid) = self.player.player_guid_like_cpp() else {
            return;
        };
        let Some((race, _sex, current_form, transform_spell, native_display)) =
            self.player.player_shape_display_state()
        else {
            return;
        };
        let snapshot = self
            .player
            .aura_subsystem_snapshot_like_cpp()
            .unwrap_or_default();

        let (target_form, desired_display) = match mutation {
            RepresentedShapeshiftMutationLikeCpp::Applied { form_id } => {
                let model = resolve_form_model_like_cpp(
                    self.form_store,
                    form_id,
                    mutated_spell_id,
                    race,
                    &snapshot,
                );
                let display = model.filter(|&model_id| {
                    if model_id == 0 {
                        return false;
                    }
                    // C++ `SpellAuraEffects.cpp:1846-1848`:
                    // `if (!transformSpellInfo || !GetSpellInfo()->IsPositive()) target->SetDisplayId(modelid);`
                    if transform_spell == 0 {
                        return true;
                    }
                    self.spell_store
                        .and_then(|s| s.get(mutated_spell_id))
                        .is_some_and(|info| !wow_data::represented_spell_is_positive_like_cpp(info))
                });
                (form_id, display)
            }
            RepresentedShapeshiftMutationLikeCpp::Removed {
                removed_form,
                new_form,
            } => {
                let removed_had_model = resolve_form_model_like_cpp(
                    self.form_store,
                    removed_form,
                    mutated_spell_id,
                    race,
                    &snapshot,
                )
                .is_some();
                let restored = if !removed_had_model {
                    None
                } else if new_form > 0 {
                    let active_spell = snapshot
                        .runtime_applications_like_cpp()
                        .values()
                        .find_map(|aura| {
                            let info = self.spell_store?.get(aura.spell_id)?;
                            (wow_world_spell::shapeshift_form_of_spell_like_cpp(info)
                                == Some(new_form))
                            .then_some(aura.spell_id)
                        })
                        .unwrap_or(0);
                    resolve_form_model_like_cpp(
                        self.form_store,
                        new_form,
                        active_spell,
                        race,
                        &snapshot,
                    )
                    .or((native_display != 0).then_some(native_display))
                } else if transform_spell == 0 && native_display != 0 {
                    Some(native_display)
                } else {
                    None
                };
                (new_form, restored)
            }
        };

        let display_changed = desired_display
            .and_then(|display_id| self.player.set_player_display_model(display_id))
            .unwrap_or(false);

        if self.player.is_logged_in_like_cpp() {
            let player_pos_and_display = self.player.mutate_owned_player_unit_like_cpp(|unit| {
                (unit.world().position(), unit.data().display_id)
            });
            if let Some((pos, current_display_id)) = player_pos_and_display {
                let max_bit = UNIT_DATA_SHAPESHIFT_FORM_BIT.max(UNIT_DATA_DISPLAY_ID_BIT) + 1;
                let mut mask = UpdateMask::new(max_bit);
                mask.set(UNIT_DATA_SHAPESHIFT_FORM_BIT);
                if display_changed {
                    mask.set(UNIT_DATA_DISPLAY_ID_BIT);
                }
                let update = PlayerValuesUpdate {
                    changed_object_type_mask: 0,
                    object_data: None,
                    unit_data: Some(UnitDataUpdate {
                        mask,
                        aura_state: 0,
                        aura_state_per_caster: Vec::new(),
                        values: UnitDataValues {
                            display_id: current_display_id,
                            shapeshift_form: u8::try_from(target_form)
                                .unwrap_or(u8::try_from(current_form).unwrap_or(0)),
                            ..Default::default()
                        },
                    }),
                    player_data: None,
                    active_player_data: None,
                    derived_stats: None,
                };
                let _ = self
                    .player
                    .packet_publication_like_cpp()
                    .publish_and_broadcast_player_values_update_like_cpp(
                        player_guid,
                        pos,
                        &update,
                    );
            }
            self.mount
                .update_player_collision_height_like_cpp(&self.player, self.consumer_test);
            // C++ `SpellAuraEffects.cpp:1894`: `UpdateCollisionHeightReason::Force = 2`.
            self.mount
                .send_movement_set_collision_height_like_cpp(&self.player, 2);
        }
    }
}
