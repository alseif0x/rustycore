//! `SpellCastData` cast flags and optional sections for represented
//! Player-origin normal casts.
//!
//! Classic anchors at `a5f8da2ebf5424bf0450ca4e08843ecbf72577bd`:
//! `Spells/Spell.cpp::SendSpellStart` assembles `CAST_FLAG_HAS_TRAJECTORY`
//! plus the conditional `PENDING`, `PROJECTILE`, `POWER_LEFT_SELF`,
//! `IMMUNITY` and `HEAL_PREDICTION` bits and then writes exactly the sections
//! its own flags selected. `Spells/Spell.cpp::SendSpellGo` assembles
//! `CAST_FLAG_UNKNOWN_9` plus `PENDING`, `PROJECTILE`, `POWER_LEFT_SELF`, the
//! Death Knight `NO_GCD | RUNE_LIST` pair, `RUNE_LIST` for
//! `SPELL_EFFECT_ACTIVATE_RUNE`, `ADJUST_MISSILE` for a trajectory cast, and
//! `NO_GCD` when the spell has no `StartRecoveryTime`.
//! `Server/Packets/SpellPackets.cpp:334-446` fixes the serialized order, and
//! the presence bits are written from the sections themselves rather than
//! inferred from these flags.
//!
//! Start and Go deliberately do not populate identical optional fields:
//! `IMMUNITY` and `HEAL_PREDICTION` are Start-only, `RUNE_LIST` and
//! `ADJUST_MISSILE` are Go-only, and Start samples power before the debit
//! while Go samples what remains after it.
//!
//! # Represented value limits
//!
//! Every section C++ writes is written here with the same presence and the
//! same structure, so the wire shape does not diverge:
//!
//! * `RemainingRunes` writes pre-debit `Start` (`Spell::m_runesState`) and
//!   post-debit/post-launch `Count` derived from the canonical `PowerType::Runes`
//!   resource; the cooldown vector stays empty matching C++ 3.4.3's commented-out
//!   `Cooldowns` loop (`Spell.cpp:4844-4851`).
//! * `AmmoDisplayID` implements C++ `Spell::GetSpellCastDataAmmo`
//!   (`Spell.cpp:4900-4919`) for Player casters: thrown ranged weapon display
//!   (including transmog appearance) or `5996` when carrying aura `46699`
//!   ("Requires No Ammo"); C++ discards `AmmoInventoryType`, so it stays absent.
//! * `Immunities` populates both `School` (`Unit::GetSchoolImmunityMask`) and
//!   `Value` (`SpellInfo::GetMechanicImmunityMask` for `MECHANIC_SILENCE` and
//!   `MECHANIC_INTERRUPT` gated by `SpellInfo::CanBeInterrupted`).

use crate::SessionSpellState;
use wow_constants::PowerType;
use wow_entities::{EQUIPMENT_SLOT_RANGED, INVENTORY_SLOT_BAG_0, SpellCastMetadata};
use wow_world_core::session::{HubRef, creature_ai_spell_difficulty_chain_like_cpp};

/// C++ `SpellCastFlags` (`Spells/Spell.h:76-111`).
pub(crate) mod cast_flags_like_cpp {
    pub(crate) const HAS_TRAJECTORY: u32 = 0x0000_0002;
    pub(crate) const PROJECTILE: u32 = 0x0000_0020;
    pub(crate) const UNKNOWN_9: u32 = 0x0000_0100;
    pub(crate) const POWER_LEFT_SELF: u32 = 0x0000_0800;
    pub(crate) const ADJUST_MISSILE: u32 = 0x0002_0000;
    pub(crate) const NO_GCD: u32 = 0x0004_0000;
    pub(crate) const RUNE_LIST: u32 = 0x0020_0000;
    pub(crate) const IMMUNITY: u32 = 0x0400_0000;
    pub(crate) const HEAL_PREDICTION: u32 = 0x4000_0000;
}

/// C++ `SharedDefines.h` values consumed by the two writers.
const SPELL_ATTR0_USES_RANGED_SLOT_LIKE_CPP: u32 = 0x0000_0002;
const SPELL_ATTR10_USES_RANGED_SLOT_COSMETIC_ONLY_LIKE_CPP: u32 = 0x0000_0004;
const SPELL_ATTR0_CU_NEEDS_AMMO_DATA_LIKE_CPP: u32 = 0x0008_0000;
const SPELL_ATTR7_NO_UI_NOT_INTERRUPTIBLE_LIKE_CPP: u32 = 0x0000_2000;
const SPELL_ATTR8_HEAL_PREDICTION_LIKE_CPP: u32 = 0x0100_0000;
const SPELL_AURA_INTERRUPT_FLAG_DAMAGE_LIKE_CPP: u32 = 0x0000_0002;
const SPELL_AURA_INTERRUPT_FLAG_ENTERING_COMBAT_LIKE_CPP: u32 = 0x1000_0000;
const SPELL_AURA_PREVENT_INTERRUPT_LIKE_CPP: i32 = 203;
const MECHANIC_SILENCE_LIKE_CPP: u32 = 9;
const MECHANIC_INTERRUPT_LIKE_CPP: u32 = 26;
const SPELL_EFFECT_ACTIVATE_RUNE_LIKE_CPP: u32 = 146;
const CLASS_DEATH_KNIGHT_LIKE_CPP: u8 = 6;
const MAX_DEATH_KNIGHT_RUNES_LIKE_CPP: i32 = 6;
const INVTYPE_THROWN_LIKE_CPP: i8 = 25;
const SPELL_REQUIRES_NO_AMMO_LIKE_CPP: i32 = 46_699;
const NORMAL_ARROW_DISPLAY_ID_LIKE_CPP: i32 = 5_996;

/// Derive the Death Knight ready-rune bitmask (`Player::GetRunesState`, 6 bits)
/// from canonical `Player::dk_runes()` when initialized, falling back to scalar
/// `PowerType::Runes` (`0..=6` -> `0x00..=0x3F`) for uninitialized fixtures.
#[must_use]
pub(crate) fn player_runes_state_mask_like_cpp(player: &wow_entities::Player) -> u8 {
    if let Some(dk_runes) = player.dk_runes() {
        return dk_runes.available_mask();
    }
    let max_runes = player.get_max_power(PowerType::Runes);
    if max_runes <= 0 {
        return 0;
    }
    let ready = player
        .get_power(PowerType::Runes)
        .clamp(0, max_runes)
        .min(MAX_DEATH_KNIGHT_RUNES_LIKE_CPP) as u32;
    ((1_u16 << ready) - 1) as u8
}

/// Which of the two C++ writers is producing the payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerCastPublicationPhaseLikeCpp {
    /// `Spell::SendSpellStart`. `timed` is C++ `m_timer != 0`, which gates both
    /// the immunity masks and the heal-prediction section.
    Start { timed: bool },
    /// `Spell::SendSpellGo`.
    Go,
}

impl SessionSpellState {
    /// C++ `SpellInfo::HasAttribute` for one attribute word at the caster's
    /// current map difficulty, matching the creature representation gate.
    fn represented_cast_spell_attribute_like_cpp(
        &self,
        hub: HubRef<'_>,
        spell_id: i32,
        attribute_word: usize,
        attribute: u32,
    ) -> bool {
        let config = &hub.config.creature_aggro_config_like_cpp;
        let spell_store = config
            .spell_store
            .as_deref()
            .or_else(|| hub.catalogs.spell_store().map(AsRef::as_ref));
        let difficulty_store = config
            .difficulty_store
            .as_deref()
            .or_else(|| hub.catalogs.difficulty_store().map(AsRef::as_ref));
        spell_store.is_some_and(|store| {
            store.has_attribute_for_difficulty_like_cpp(
                spell_id,
                hub.core.current_map_difficulty_id_like_cpp(),
                difficulty_store,
                attribute_word,
                attribute,
            )
        })
    }

    /// C++ `SPELL_ATTR0_CU_NEEDS_AMMO_DATA`, a `SpellMgr` custom attribute.
    fn represented_cast_needs_ammo_data_like_cpp(&self, hub: HubRef<'_>, spell_id: i32) -> bool {
        let config = &hub.config.creature_aggro_config_like_cpp;
        let Ok(spell_id) = u32::try_from(spell_id) else {
            return false;
        };
        config
            .spell_custom_attribute_store
            .as_ref()
            .is_some_and(|store| {
                creature_ai_spell_difficulty_chain_like_cpp(
                    hub.core.current_map_difficulty_id_like_cpp(),
                    config,
                )
                .into_iter()
                .any(|difficulty_id| {
                    store.attributes_for_spell_difficulty_like_cpp(
                        spell_id,
                        u32::from(difficulty_id),
                    ) & SPELL_ATTR0_CU_NEEDS_AMMO_DATA_LIKE_CPP
                        != 0
                })
            })
    }

    /// C++ `SendSpellStart`/`SendSpellGo` `CAST_FLAG_PROJECTILE` condition.
    fn represented_cast_is_projectile_like_cpp(&self, hub: HubRef<'_>, spell_id: i32) -> bool {
        self.represented_cast_spell_attribute_like_cpp(
            hub,
            spell_id,
            0,
            SPELL_ATTR0_USES_RANGED_SLOT_LIKE_CPP,
        ) || self.represented_cast_spell_attribute_like_cpp(
            hub,
            spell_id,
            10,
            SPELL_ATTR10_USES_RANGED_SLOT_COSMETIC_ONLY_LIKE_CPP,
        ) || self.represented_cast_needs_ammo_data_like_cpp(hub, spell_id)
    }

    /// C++ `SendSpellGo` `CAST_FLAG_RUNE_LIST`: any `SPELL_EFFECT_ACTIVATE_RUNE`
    /// spell, or any Death Knight cast that does not ignore power cost. A
    /// represented normal request never ignores power cost.
    fn represented_cast_needs_rune_list_like_cpp(
        &self,
        hub: HubRef<'_>,
        spell: &wow_data::SpellInfo,
    ) -> bool {
        spell
            .effects()
            .iter()
            .any(|effect| effect.effect == SPELL_EFFECT_ACTIVATE_RUNE_LIKE_CPP)
            || self.represented_player_class_id_like_cpp(hub) == Some(CLASS_DEATH_KNIGHT_LIKE_CPP)
    }

    fn represented_player_class_id_like_cpp(&self, hub: HubRef<'_>) -> Option<u8> {
        hub.core
            .with_owned_player_like_cpp(|player| player.unit().data().class_id)
    }

    /// C++ `Unit::GetSchoolImmunityMask` over the represented aura owner.
    pub(crate) fn represented_school_immunity_mask_like_cpp(&self, hub: HubRef<'_>) -> u32 {
        hub.core
            .with_owned_player_like_cpp(|player| {
                player.unit().subsystems().auras.aura_school_mask_like_cpp(
                    wow_data::spell::aura_types::SPELL_AURA_SCHOOL_IMMUNITY,
                )
            })
            .unwrap_or(0)
    }

    /// C++ `Unit::GetMechanicImmunityMask` over both `applied_aura_types` and
    /// DB2-backed `runtime_applications_like_cpp()`.
    fn represented_caster_mechanic_immunity_mask_like_cpp(&self, hub: HubRef<'_>) -> u64 {
        let spell_store = hub
            .config
            .creature_aggro_config_like_cpp
            .spell_store
            .as_deref()
            .or_else(|| hub.catalogs.spell_store().map(AsRef::as_ref));
        hub.core
            .with_owned_player_like_cpp(|player| {
                let auras = &player.unit().subsystems().auras;
                let mut mask = auras.mechanic_immunity_mask_like_cpp();
                if let Some(store) = spell_store {
                    for app in auras.runtime_applications_like_cpp().values() {
                        let Some(source_spell) = store.get(app.spell_id) else {
                            continue;
                        };
                        for effect in source_spell.effects() {
                            if app.effect_mask != 0 {
                                let Some(bit) = 1_u32.checked_shl(effect.effect_index) else {
                                    continue;
                                };
                                if app.effect_mask & bit == 0 {
                                    continue;
                                }
                            }
                            if effect.effect_aura
                                == wow_data::spell::aura_types::SPELL_AURA_MECHANIC_IMMUNITY
                                && let Ok(mech_u32) = u32::try_from(effect.effect_misc_value_1)
                                && mech_u32 > 0
                                && mech_u32 < u64::BITS
                            {
                                mask |= 1_u64 << mech_u32;
                            } else if effect.effect_aura
                                == wow_data::spell::aura_types::SPELL_AURA_MECHANIC_IMMUNITY_MASK
                            {
                                mask |= u64::from(effect.effect_misc_value_1 as u32) << 1;
                            }
                        }
                    }
                }
                mask
            })
            .unwrap_or(0)
    }

    /// C++ `SpellInfo::CanBeInterrupted(nullptr, caster, ignoreImmunity)`
    /// (`SpellInfo.cpp:1428-1438`) for a Player caster.
    fn represented_spell_can_be_interrupted_like_cpp(
        &self,
        hub: HubRef<'_>,
        spell_id: i32,
        caster_mechanic_immunity_mask: u64,
        ignore_immunity: bool,
    ) -> bool {
        let config = &hub.config.creature_aggro_config_like_cpp;
        let spell_store = config
            .spell_store
            .as_deref()
            .or_else(|| hub.catalogs.spell_store().map(AsRef::as_ref));
        let difficulty_store = config
            .difficulty_store
            .as_deref()
            .or_else(|| hub.catalogs.difficulty_store().map(AsRef::as_ref));
        let difficulty_id = hub.core.current_map_difficulty_id_like_cpp();

        let Some(store) = spell_store else {
            return false;
        };
        if store.has_attribute_for_difficulty_like_cpp(
            spell_id,
            difficulty_id,
            difficulty_store,
            7,
            SPELL_ATTR7_NO_UI_NOT_INTERRUPTIBLE_LIKE_CPP,
        ) {
            return true;
        }
        let channel_flags = store
            .channel_interrupt_flags_for_difficulty_like_cpp(
                spell_id,
                difficulty_id,
                difficulty_store,
            )
            .unwrap_or([0, 0]);
        if channel_flags[0]
            & (SPELL_AURA_INTERRUPT_FLAG_DAMAGE_LIKE_CPP
                | SPELL_AURA_INTERRUPT_FLAG_ENTERING_COMBAT_LIKE_CPP)
            != 0
        {
            return true;
        }
        let cast_flags = store.cast_interrupt_flags_for_difficulty_like_cpp(
            spell_id,
            difficulty_id,
            difficulty_store,
        );
        if cast_flags
            & (wow_data::spell::cast_prerequisites::SPELL_INTERRUPT_FLAG_DAMAGE_CANCELS_PLAYER_ONLY
                | wow_data::spell::cast_prerequisites::SPELL_INTERRUPT_FLAG_DAMAGE_CANCELS)
            != 0
        {
            return true;
        }
        let prevention_type = u32::try_from(spell_id)
            .ok()
            .and_then(|id| {
                store
                    .prevention_type_at_difficulty_like_cpp(id, difficulty_id, difficulty_store)
                    .ok()
            })
            .unwrap_or(0);
        (ignore_immunity || (caster_mechanic_immunity_mask & (1_u64 << MECHANIC_INTERRUPT_LIKE_CPP)) == 0)
            && !self.represented_has_aura_type_with_affect_mask_like_cpp(
                hub,
                SPELL_AURA_PREVENT_INTERRUPT_LIKE_CPP,
                spell_id,
            )
            && (prevention_type & wow_data::spell::cast_prerequisites::SPELL_PREVENTION_TYPE_SILENCE)
                != 0
    }

    /// C++ `SpellInfo::GetMechanicImmunityMask(Unit const* caster)`
    /// (`SpellInfo.cpp:3858-3873`): returns the `(1 << MECHANIC_SILENCE) | (1 << MECHANIC_INTERRUPT)`
    /// bits from the caster's mechanic immunity mask when the spell can be
    /// interrupted (`CanBeInterrupted(nullptr, caster, true)`).
    pub(crate) fn represented_mechanic_immunity_mask_like_cpp(
        &self,
        hub: HubRef<'_>,
        spell_id: i32,
    ) -> u32 {
        let caster_mask = self.represented_caster_mechanic_immunity_mask_like_cpp(hub);
        if caster_mask == 0 {
            return 0;
        }
        if !self.represented_spell_can_be_interrupted_like_cpp(hub, spell_id, caster_mask, true) {
            return 0;
        }
        let mut out = 0_u64;
        if caster_mask & (1_u64 << MECHANIC_SILENCE_LIKE_CPP) != 0 {
            out |= 1_u64 << MECHANIC_SILENCE_LIKE_CPP;
        }
        if caster_mask & (1_u64 << MECHANIC_INTERRUPT_LIKE_CPP) != 0 {
            out |= 1_u64 << MECHANIC_INTERRUPT_LIKE_CPP;
        }
        out as u32
    }

    /// C++ `SendSpellStart`/`SendSpellGo` `CAST_FLAG_POWER_LEFT_SELF` rows.
    ///
    /// The whole section is gated on at least one non-health cost, and each
    /// row reports the caster's power at call time: before the debit for
    /// Start, after it for Go.
    fn represented_cast_remaining_power_like_cpp(
        &self,
        hub: HubRef<'_>,
        spell: &wow_data::SpellInfo,
    ) -> Vec<wow_packet::packets::spell::SpellPowerData> {
        let difficulty = hub.core.current_map_difficulty_id_like_cpp();
        let school_mask = hub
            .catalogs
            .spell_school_mask_for_difficulty_like_cpp(spell.spell_id.max(0) as u32, difficulty)
            as i32;
        let catalogs = super::power_cost::PlayerPowerCostCatalogsLikeCpp {
            spell_store: hub.catalogs.spell_store().map(AsRef::as_ref),
            difficulty_store: hub.catalogs.difficulty_store().map(AsRef::as_ref),
            class_options: hub
                .catalogs
                .spell_catalogs
                .spell_class_options_store()
                .map(AsRef::as_ref),
            shapeshift_forms: hub
                .catalogs
                .spell_catalogs
                .spell_shapeshift_form_store()
                .map(AsRef::as_ref),
            power_types: hub.catalogs.power_type_store_like_cpp(),
        };
        hub.core
            .with_owned_player_like_cpp(|player| {
                let costs = super::power_cost::calc_player_spell_power_costs_like_cpp(
                    player,
                    spell,
                    difficulty,
                    school_mask,
                    catalogs,
                );
                if !costs
                    .iter()
                    .any(|cost| cost.power_type != PowerType::Health as i8)
                {
                    return Vec::new();
                }
                costs
                    .iter()
                    .filter_map(|cost| {
                        let power =
                            <PowerType as num_traits::FromPrimitive>::from_i8(cost.power_type)?;
                        Some(wow_packet::packets::spell::SpellPowerData {
                            amount: player.get_power(power),
                            power_type: cost.power_type,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// C++ `Spell::GetSpellCastDataAmmo` (`Spell.cpp:4900-4919`) for a Player caster.
    ///
    /// Inspects `EQUIPMENT_SLOT_RANGED` via `Player::GetWeaponForAttack(RANGED_ATTACK)`
    /// (excluding broken items with `max_durability > 0 && durability == 0`):
    /// - `INVTYPE_THROWN` (`25`): returns `Item::GetDisplayId(player)` (honoring transmog).
    /// - Otherwise, when the player carries aura `46699` ("Requires No Ammo"): returns `5996`.
    /// - Otherwise returns `0`. C++ discards `ammoInventoryType`, so `AmmoInventoryType` stays absent.
    fn represented_cast_ammo_display_id_like_cpp(&self, hub: HubRef<'_>) -> i32 {
        let item_store = hub.catalogs.items.store.as_deref();
        let mod_app_store = hub.catalogs.items.modified_appearance_store.as_deref();
        let app_store = hub.catalogs.items.appearance_store.as_deref();
        hub.core
            .with_owned_player_like_cpp(|player| {
                let inv_rt = player.inventory_runtime_like_cpp();
                let ranged_guid = player
                    .get_item_by_pos(INVENTORY_SLOT_BAG_0, EQUIPMENT_SLOT_RANGED)
                    .or_else(|| {
                        inv_rt
                            .inventory_items()
                            .get(&EQUIPMENT_SLOT_RANGED)
                            .map(|item| item.guid)
                    })?;
                let ranged_item = inv_rt.item_objects().get(&ranged_guid)?;
                let item_data = ranged_item.data();
                if item_data.max_durability > 0 && item_data.durability == 0 {
                    return Some(0);
                }
                let entry_id = ranged_item.object().entry();
                let inv_type = item_store
                    .and_then(|store| store.get(entry_id))
                    .map(|record| record.inventory_type)
                    .or_else(|| {
                        hub.catalogs
                            .item_storage_template(entry_id)
                            .map(|tpl| tpl.inventory_type as i8)
                    })?;
                if inv_type == INVTYPE_THROWN_LIKE_CPP {
                    let active_talent_group = usize::from(
                        player
                            .lifecycle_metadata()
                            .active_talent_group
                            .unwrap_or(0),
                    );
                    let display_id = ranged_item
                        .display_id_like_cpp(
                            active_talent_group,
                            |mod_app_id| {
                                if mod_app_id == 0 {
                                    return None;
                                }
                                let modified = mod_app_store?.get(mod_app_id)?;
                                let appearance_id =
                                    u32::try_from(modified.item_appearance_id).ok()?;
                                app_store?.item_display_info_id(appearance_id)
                            },
                            |id, appearance_mod_id| {
                                hub.catalogs.item_display_id(id, appearance_mod_id)
                            },
                        )
                        .unwrap_or(0);
                    return Some(display_id as i32);
                }
                let auras = &player.unit().subsystems().auras;
                let has_no_ammo_aura = auras.has_aura_spell_like_cpp(SPELL_REQUIRES_NO_AMMO_LIKE_CPP as u32)
                    || auras
                        .runtime_applications_like_cpp()
                        .values()
                        .any(|aura| aura.spell_id == SPELL_REQUIRES_NO_AMMO_LIKE_CPP);
                if has_no_ammo_aura {
                    Some(NORMAL_ARROW_DISPLAY_ID_LIKE_CPP)
                } else {
                    Some(0)
                }
            })
            .flatten()
            .unwrap_or(0)
    }

    /// C++ cast flags and the optional sections they select, for one phase.
    ///
    /// Flags are assembled first and the sections are then filled exactly
    /// where the flag selected them, mirroring both C++ writers.
    pub fn player_cast_publication_like_cpp(
        &self,
        hub: HubRef<'_>,
        spell: &wow_data::SpellInfo,
        metadata: &SpellCastMetadata,
        phase: PlayerCastPublicationPhaseLikeCpp,
    ) -> (wow_packet::packets::spell::SpellCastData, u32) {
        let remaining_power = self.represented_cast_remaining_power_like_cpp(hub, spell);
        let mut cast_data = wow_packet::packets::spell::SpellCastData::default();
        let mut cast_flags = 0_u32;
        if metadata.server_normal_cast_like_cpp && metadata.cast_item_guid.is_some() {
            cast_data.caster_unit = hub.core.player_guid();
        }

        // `CAST_FLAG_PENDING` is deliberately absent from both phases: C++ sets
        // it only for a triggered cast that is not `m_fromClient`, and every
        // cast produced by this path is a normal client request.
        if !remaining_power.is_empty() {
            cast_flags |= cast_flags_like_cpp::POWER_LEFT_SELF;
            cast_data.remaining_power = remaining_power;
        }
        if self.represented_cast_is_projectile_like_cpp(hub, spell.spell_id) {
            cast_flags |= cast_flags_like_cpp::PROJECTILE;
            cast_data.ammo_display_id = Some(self.represented_cast_ammo_display_id_like_cpp(hub));
        }

        match phase {
            PlayerCastPublicationPhaseLikeCpp::Start { timed } => {
                cast_flags |= cast_flags_like_cpp::HAS_TRAJECTORY;
                // C++ samples both immunity masks only while `m_timer != 0`.
                let (school, mechanic) = if timed {
                    (
                        self.represented_school_immunity_mask_like_cpp(hub),
                        self.represented_mechanic_immunity_mask_like_cpp(hub, spell.spell_id),
                    )
                } else {
                    (0, 0)
                };
                if school != 0 || mechanic != 0 {
                    cast_flags |= cast_flags_like_cpp::IMMUNITY;
                    cast_data.immunities = wow_packet::packets::spell::CreatureImmunities {
                        school,
                        value: mechanic,
                    };
                }
                if timed
                    && self.represented_cast_spell_attribute_like_cpp(
                        hub,
                        spell.spell_id,
                        8,
                        SPELL_ATTR8_HEAL_PREDICTION_LIKE_CPP,
                    )
                {
                    // `UpdateSpellHealPrediction` is not represented; C++ also
                    // writes a zeroed prediction when it has nothing to add.
                    cast_flags |= cast_flags_like_cpp::HEAL_PREDICTION;
                }
            }
            PlayerCastPublicationPhaseLikeCpp::Go => {
                cast_flags |= cast_flags_like_cpp::UNKNOWN_9;
                if self.represented_cast_needs_rune_list_like_cpp(hub, spell) {
                    cast_flags |= cast_flags_like_cpp::RUNE_LIST;
                    if self.represented_player_class_id_like_cpp(hub)
                        == Some(CLASS_DEATH_KNIGHT_LIKE_CPP)
                    {
                        // C++ pairs NO_GCD with RUNE_LIST for the Death Knight
                        // branch only, not for SPELL_EFFECT_ACTIVATE_RUNE.
                        cast_flags |= cast_flags_like_cpp::NO_GCD;
                    }
                    let (after, cooldowns) = hub
                        .core
                        .with_owned_player_like_cpp(|player| {
                            if let Some(dk_runes) = player.dk_runes() {
                                let snap = dk_runes.to_rune_data_snapshot();
                                (snap.count, snap.cooldowns)
                            } else {
                                (player_runes_state_mask_like_cpp(player), Vec::new())
                            }
                        })
                        .unwrap_or((0, Vec::new()));
                    let start = metadata.start_runes_state_like_cpp.unwrap_or(after);
                    cast_data.remaining_runes = Some(wow_packet::packets::spell::RuneData {
                        start,
                        count: after,
                        cooldowns,
                    });
                }
                if metadata.request_has_trajectory_like_cpp {
                    cast_flags |= cast_flags_like_cpp::ADJUST_MISSILE;
                    cast_data.missile_trajectory =
                        wow_packet::packets::spell::MissileTrajectoryResult {
                            travel_time: metadata.missile_travel_time_ms_like_cpp,
                            pitch: metadata.request_trajectory_pitch_like_cpp,
                        };
                }
                let has_global_cooldown = if metadata.server_normal_cast_like_cpp {
                    metadata.server_normal_started_global_cooldown
                } else {
                    spell.cooldown_ms != 0
                };
                if !has_global_cooldown {
                    cast_flags |= cast_flags_like_cpp::NO_GCD;
                }
            }
        }

        (cast_data, cast_flags)
    }
}
