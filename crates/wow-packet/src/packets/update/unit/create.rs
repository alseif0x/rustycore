//! Create packets.
//!
//! Separated from unit.rs under #689.

use super::*;

// ── CreatureCreateData ──────────────────────────────────────────────

pub use wow_entities::creature_create::CreatureCreateData;

/// Viewer-specific flags, ownership/pet fields, and passenger transport
/// attachment for a creature/pet CREATE block (`UnitData::WriteCreate`,
/// `UpdateFields.cpp:667-837`).
#[derive(Debug, Clone, Default)]
pub struct UnitCreateExtrasLikeCpp {
    /// C++ `Unit::GetUpdateFieldFlagsFor(viewer)` bits (`0x01` Owner, `0x04` UnitAll, `0x08` Empath).
    pub update_field_flags: u8,
    /// C++ `ObjectData::DynamicFlags`.
    pub dynamic_flags: u32,
    pub charm: ObjectGuid,
    pub summon: ObjectGuid,
    pub critter: ObjectGuid,
    pub charmed_by: ObjectGuid,
    pub summoned_by: ObjectGuid,
    pub created_by: ObjectGuid,
    pub demon_creator: ObjectGuid,
    pub look_at_controller_target: ObjectGuid,
    pub target: ObjectGuid,
    pub battle_pet_companion_guid: ObjectGuid,
    pub pet_number: u32,
    pub pet_name_timestamp: u32,
    pub pet_experience: u32,
    pub pet_next_level_experience: u32,
    pub created_by_spell: i32,
    pub pet_flags: u8,
    pub shapeshift_form: u8,
    pub min_damage: f32,
    pub max_damage: f32,
    pub min_offhand_damage: f32,
    pub max_offhand_damage: f32,
    pub stats: [i32; 5],
    pub resistances: [i32; 7],
    pub base_health: i32,
    pub attack_power: i32,
    pub ranged_attack_power: i32,
    /// C++ `Unit::m_movementInfo.transport` when riding a vehicle seat or transport.
    pub transport: Option<TransportInfo>,
    /// C++ `WorldObject::GetSmoothPhasing()->GetInfoForSeer(viewer)` (`Object.cpp:154-155`).
    pub smooth_phasing: Option<wow_entities::SmoothPhasingInfoLikeCpp>,
}

impl UnitCreateExtrasLikeCpp {
    #[must_use]
    pub fn is_default_like_cpp(&self) -> bool {
        self.update_field_flags == 0
            && self.dynamic_flags == 0
            && self.charm.is_empty()
            && self.summon.is_empty()
            && self.critter.is_empty()
            && self.charmed_by.is_empty()
            && self.summoned_by.is_empty()
            && self.created_by.is_empty()
            && self.demon_creator.is_empty()
            && self.look_at_controller_target.is_empty()
            && self.target.is_empty()
            && self.battle_pet_companion_guid.is_empty()
            && self.pet_number == 0
            && self.pet_name_timestamp == 0
            && self.pet_experience == 0
            && self.pet_next_level_experience == 0
            && self.created_by_spell == 0
            && self.pet_flags == 0
            && self.shapeshift_form == 0
            && self.min_damage == 0.0
            && self.max_damage == 0.0
            && self.min_offhand_damage == 0.0
            && self.max_offhand_damage == 0.0
            && self.stats == [0; 5]
            && self.resistances == [0; 7]
            && self.base_health == 0
            && self.attack_power == 0
            && self.ranged_attack_power == 0
            && self.transport.is_none()
            && self.smooth_phasing.is_none()
    }
}

/// Wire encoding for the creature CREATE values block; it lives here because the
/// domain crate must not know about packets. The two value-block helpers are part of
/// the trait so the encoding body is unchanged by the move.
pub trait CreatureCreateEncodeLikeCpp {
    fn write_values_create(&self, pkt: &mut WorldPacket);
    fn write_values_create_with_extras_like_cpp(
        &self,
        pkt: &mut WorldPacket,
        extras: Option<&UnitCreateExtrasLikeCpp>,
    );
    fn write_object_data(&self, buf: &mut WorldPacket);
    fn write_unit_data(&self, buf: &mut WorldPacket);
}

impl CreatureCreateEncodeLikeCpp for CreatureCreateData {
    /// Write the complete values block for CREATE (no change masks) with default flags (0x00).
    fn write_values_create(&self, pkt: &mut WorldPacket) {
        self.write_values_create_with_extras_like_cpp(pkt, None);
    }

    /// Write the complete values block for CREATE honoring `UpdateFieldFlag`
    /// (`Owner` = 0x01, `UnitAll` = 0x04, `Empath` = 0x08) and live ownership/pet
    /// fields (`UpdateFields.cpp:667-837`).
    fn write_values_create_with_extras_like_cpp(
        &self,
        pkt: &mut WorldPacket,
        extras: Option<&UnitCreateExtrasLikeCpp>,
    ) {
        let mut buf = WorldPacket::new_empty();
        let flags = extras.map_or(0x00, |e| e.update_field_flags);

        buf.write_uint8(flags);

        buf.write_int32(self.entry as i32); // EntryId
        buf.write_uint32(extras.map_or(0, |e| e.dynamic_flags)); // DynamicFlags
        buf.write_float(self.scale); // Scale

        write_creature_unit_data_with_extras_like_cpp(self, &mut buf, flags, extras);

        let data = buf.into_data();
        pkt.write_uint32(data.len() as u32);
        pkt.write_bytes(&data);
    }

    fn write_object_data(&self, buf: &mut WorldPacket) {
        buf.write_int32(self.entry as i32); // EntryId (non-zero for creatures)
        buf.write_uint32(0); // DynamicFlags
        buf.write_float(self.scale); // Scale
    }

    fn write_unit_data(&self, buf: &mut WorldPacket) {
        write_creature_unit_data_with_extras_like_cpp(self, buf, 0x00, None);
    }
}

fn write_creature_unit_data_with_extras_like_cpp(
    data: &CreatureCreateData,
    buf: &mut WorldPacket,
    flags: u8,
    extras: Option<&UnitCreateExtrasLikeCpp>,
) {
    let is_owner = flags & 0x01 != 0;
    let has_unit_all = flags & (0x01 | 0x04) != 0;
    let has_empath = flags & (0x01 | 0x08) != 0;

    // Health / MaxHealth
    buf.write_int64(data.health);
    buf.write_int64(data.max_health);

    // DisplayId
    buf.write_int32(data.display_id as i32);

    // NpcFlags[2] (split 64-bit into two u32s)
    buf.write_uint32(data.npc_flags as u32);
    buf.write_uint32((data.npc_flags >> 32) as u32);

    // StateSpellVisualID, StateAnimID, StateAnimKitID.
    // C++ Creature::UpdateEntry (Creature.cpp:613) seeds StateAnimID with
    // DB2Manager::GetEmptyAnimStateID() = 1772 (DB2Stores.cpp:1765).
    const EMPTY_ANIM_STATE_ID_LIKE_CPP: i32 = 1772;
    buf.write_int32(0);
    buf.write_int32(EMPTY_ANIM_STATE_ID_LIKE_CPP);
    buf.write_int32(0);

    // StateWorldEffectIDs.Count
    buf.write_int32(0);

    // PackedGuids (`UpdateFields.cpp:667-679`)
    buf.write_packed_guid(&extras.map_or(ObjectGuid::EMPTY, |e| e.charm));
    buf.write_packed_guid(&extras.map_or(ObjectGuid::EMPTY, |e| e.summon));
    if is_owner {
        buf.write_packed_guid(&extras.map_or(ObjectGuid::EMPTY, |e| e.critter));
    }
    buf.write_packed_guid(&extras.map_or(ObjectGuid::EMPTY, |e| e.charmed_by));
    buf.write_packed_guid(&extras.map_or(ObjectGuid::EMPTY, |e| e.summoned_by));
    buf.write_packed_guid(&extras.map_or(ObjectGuid::EMPTY, |e| e.created_by));
    buf.write_packed_guid(&extras.map_or(ObjectGuid::EMPTY, |e| e.demon_creator));
    buf.write_packed_guid(&extras.map_or(ObjectGuid::EMPTY, |e| e.look_at_controller_target));
    buf.write_packed_guid(&extras.map_or(ObjectGuid::EMPTY, |e| e.target));
    buf.write_packed_guid(&extras.map_or(ObjectGuid::EMPTY, |e| e.battle_pet_companion_guid));

    // BattlePetDBID
    buf.write_uint64(0);

    // ChannelData: SpellID + SpellXSpellVisualID
    buf.write_int32(0);
    buf.write_int32(0);

    // SummonedByHomeRealm
    buf.write_uint32(0);

    // Race, ClassId, PlayerClassId, Sex, DisplayPower
    buf.write_uint8(0); // Race (0 for creatures)
    buf.write_uint8(data.unit_class);
    buf.write_uint8(0); // PlayerClassId (0 for creatures)
    buf.write_uint8(0); // Sex
    buf.write_uint8(data.display_power);

    // OverrideDisplayPowerID
    buf.write_int32(0);

    // PowerRegenFlatModifier[10] & PowerRegenInterruptedFlatModifier[10] (`Owner | UnitAll`)
    if has_unit_all {
        for _ in 0..10 {
            buf.write_float(0.0);
            buf.write_float(0.0);
        }
    }

    // Power[10], MaxPower[10], ModPowerRegen[10]
    for index in 0..10 {
        buf.write_int32(data.power[index]);
        buf.write_int32(data.max_power[index]);
        buf.write_float(0.0); // ModPowerRegen
    }

    // Level, EffectiveLevel, ContentTuningID, Scaling fields (9x i32)
    buf.write_int32(data.level as i32);
    buf.write_int32(data.level as i32);
    buf.write_int32(0); // ContentTuningID
    buf.write_int32(0); // ScalingLevelMin
    buf.write_int32(0); // ScalingLevelMax
    buf.write_int32(0); // ScalingLevelDelta
    buf.write_int32(0); // ScalingFactionGroup
    buf.write_int32(0); // ScalingHealthItemLevelCurveID
    buf.write_int32(0); // ScalingDamageItemLevelCurveID

    // FactionTemplate
    buf.write_int32(data.faction_template);

    // VirtualItems[3]
    for (item_id, appearance_mod_id, item_visual) in data.virtual_items {
        buf.write_int32(item_id);
        buf.write_uint16(appearance_mod_id);
        buf.write_uint16(item_visual);
    }

    // Flags, Flags2, Flags3, AuraState
    buf.write_uint32(data.unit_flags);
    buf.write_uint32(data.unit_flags2);
    buf.write_uint32(data.unit_flags3);
    buf.write_uint32(data.aura_state); // AuraState (C++ UNIT_FIELD_AURASTATE)

    // AttackRoundBaseTime[2]
    buf.write_uint32(data.base_attack_time);
    buf.write_uint32(data.base_attack_time);

    // RangedAttackRoundBaseTime (`Owner`)
    if is_owner {
        buf.write_uint32(data.ranged_attack_time);
    }

    // BoundingRadius, CombatReach, DisplayScale
    buf.write_float(data.bounding_radius);
    buf.write_float(data.combat_reach);
    buf.write_float(data.display_scale);

    // NativeDisplayID, NativeXDisplayScale, MountDisplayID
    buf.write_int32(data.native_display_id as i32);
    buf.write_float(data.native_x_display_scale);
    buf.write_int32(data.mount_display_id);

    // Damage floats (`Owner | Empath`, `UpdateFields.cpp:735-741`)
    if has_empath {
        buf.write_float(extras.map_or(0.0, |e| e.min_damage));
        buf.write_float(extras.map_or(0.0, |e| e.max_damage));
        buf.write_float(extras.map_or(0.0, |e| e.min_offhand_damage));
        buf.write_float(extras.map_or(0.0, |e| e.max_offhand_damage));
    }

    // StandState, PetTalentPoints, VisFlags, AnimTier
    buf.write_uint8(data.stand_state);
    buf.write_uint8(0);
    buf.write_uint8(data.vis_flags);
    buf.write_uint8(data.anim_tier);

    // PetNumber, PetNameTimestamp, PetExperience, PetNextLevelExperience
    buf.write_uint32(extras.map_or(0, |e| e.pet_number));
    buf.write_uint32(extras.map_or(0, |e| e.pet_name_timestamp));
    buf.write_uint32(extras.map_or(0, |e| e.pet_experience));
    buf.write_uint32(extras.map_or(0, |e| e.pet_next_level_experience));

    // ModCastingSpeed, ModSpellHaste, ModHaste, ModRangedHaste,
    // ModHasteRegen, ModTimeRate (`UpdateFields.cpp:750-756`).
    buf.write_float(1.0);
    buf.write_float(1.0);
    buf.write_float(1.0);
    buf.write_float(1.0);
    buf.write_float(1.0);
    buf.write_float(1.0);

    // CreatedBySpell, EmoteState
    buf.write_int32(extras.map_or(0, |e| e.created_by_spell));
    buf.write_int32(data.emote_state);

    // TrainingPointsUsed, TrainingPointsTotal
    buf.write_int16(0);
    buf.write_int16(0);

    // Stats[5], StatPosBuff[5], StatNegBuff[5] (`Owner`)
    if is_owner {
        let stats = extras.map_or([0; 5], |e| e.stats);
        for stat in stats {
            buf.write_int32(stat);
            buf.write_int32(0);
            buf.write_int32(0);
        }
    }

    // Resistances[7] (`Owner | Empath`)
    if has_empath {
        let resistances = extras.map_or([0; 7], |e| e.resistances);
        for resistance in resistances {
            buf.write_int32(resistance);
        }
    }

    // PowerCostModifier[7], PowerCostMultiplier[7] (`Owner`)
    if is_owner {
        for _ in 0..7 {
            buf.write_int32(0);
            buf.write_float(0.0);
        }
    }

    // ResistanceBuffModsPositive[7] + Negative[7]
    for _ in 0..7 {
        buf.write_int32(0);
        buf.write_int32(0);
    }

    // BaseMana
    buf.write_int32(data.base_mana);

    // BaseHealth (`Owner`)
    if is_owner {
        buf.write_int32(extras.map_or(0, |e| e.base_health));
    }

    // SheatheState, PvpFlags, PetFlags, ShapeshiftForm
    buf.write_uint8(data.sheathe_state);
    buf.write_uint8(data.pvp_flags);
    buf.write_uint8(extras.map_or(0, |e| e.pet_flags));
    buf.write_uint8(extras.map_or(0, |e| e.shapeshift_form));

    // AttackPower block (`Owner`, `UpdateFields.cpp:798-813`)
    if is_owner {
        buf.write_int32(extras.map_or(0, |e| e.attack_power));
        buf.write_int32(0); // AttackPowerModPos
        buf.write_int32(0); // AttackPowerModNeg
        buf.write_float(0.0); // AttackPowerMultiplier
        buf.write_int32(extras.map_or(0, |e| e.ranged_attack_power));
        buf.write_int32(0); // RangedAttackPowerModPos
        buf.write_int32(0); // RangedAttackPowerModNeg
        buf.write_float(0.0); // RangedAttackPowerMultiplier
        buf.write_int32(0); // SetAttackSpeedAura
        buf.write_float(0.0); // Lifesteal
        buf.write_float(0.0); // MinRangedDamage
        buf.write_float(0.0); // MaxRangedDamage
        buf.write_float(1.0); // MaxHealthModifier
    }

    // HoverHeight + misc fields
    buf.write_float(data.hover_height);
    buf.write_int32(0); // MinItemLevelCutoff
    buf.write_int32(0); // MinItemLevel
    buf.write_int32(0); // MaxItemLevel
    buf.write_int32(0); // WildBattlePetLevel
    buf.write_int32(0); // BattlePetCompanionNameTimestamp
    buf.write_int32(0); // InteractSpellId
    buf.write_int32(0); // ScaleDuration
    buf.write_int32(0); // LooksLikeMountID
    buf.write_int32(0); // LooksLikeCreatureID
    buf.write_int32(0); // LookAtControllerID
    buf.write_int32(0); // PerksVendorItemID
    write_empty_guid(buf); // GuildGUID

    // Dynamic array sizes: PassiveSpells, WorldEffects, ChannelObjects
    buf.write_int32(0);
    buf.write_int32(0);
    buf.write_int32(0);

    write_empty_guid(buf); // SkinningOwnerGUID

    // FlightCapabilityID, GlideEventSpeedDivisor, CurrentAreaID
    buf.write_int32(0);
    buf.write_float(0.0);
    buf.write_uint32(data.current_area_id);

    // ComboTarget (`Owner`)
    if is_owner {
        write_empty_guid(buf);
    }
}

// ── UpdateBlock ─────────────────────────────────────────────────────

// ── GameObjectCreateData ──────────────────────────────────────────

pub(in crate::packets::update) fn debug_creature_create_values_len_like_cpp(
    data: &CreatureCreateData,
    extras: Option<&UnitCreateExtrasLikeCpp>,
) -> usize {
    let mut values = WorldPacket::new_empty();
    data.write_values_create_with_extras_like_cpp(&mut values, extras);
    values.into_data().len()
}

/// Write a single CreateObject block for a creature (TypeId::Unit).
pub(in crate::packets::update) fn write_creature_create_block(
    buf: &mut WorldPacket,
    guid: &ObjectGuid,
    movement: &MovementBlock,
    create_data: &CreatureCreateData,
    extras: Option<&UnitCreateExtrasLikeCpp>,
) {
    // C++ `Object::BuildCreateUpdateBlockForPlayer` uses CreateObject2 only
    // while `Map::AddToMap` temporarily sets `m_isNewObject=true`
    // (`Map.cpp:573-575`, `Object.cpp:135`). Login visibility for creatures
    // already present in the map uses the normal CreateObject update type.
    buf.write_uint8(UpdateType::CreateObject as u8);

    // Object GUID
    buf.write_packed_guid(guid);

    // TypeId = Unit (5)
    buf.write_uint8(TypeId::Unit as u8);

    // ── 18-bit CreateObjectBits ────────────────────────────
    let has_anim_kit = create_data.ai_anim_kit_id != 0
        || create_data.movement_anim_kit_id != 0
        || create_data.melee_anim_kit_id != 0;
    let has_vehicle = create_data.vehicle_id != 0;
    let smooth_phasing = extras.and_then(|e| e.smooth_phasing);
    buf.write_bit(false); // 0: NoBirthAnim
    buf.write_bit(false); // 1: EnablePortals
    buf.write_bit(create_data.play_hover_anim); // 2: PlayHoverAnim
    buf.write_bit(true); // 3: MovementUpdate (always true for Unit)
    buf.write_bit(false); // 4: MovementTransport
    buf.write_bit(false); // 5: Stationary
    buf.write_bit(false); // 6: CombatVictim
    buf.write_bit(false); // 7: ServerTime
    buf.write_bit(has_vehicle); // 8: Vehicle
    buf.write_bit(has_anim_kit); // 9: AnimKit
    buf.write_bit(false); // 10: Rotation
    buf.write_bit(false); // 11: AreaTrigger
    buf.write_bit(false); // 12: GameObject
    buf.write_bit(smooth_phasing.is_some()); // 13: SmoothPhasing
    buf.write_bit(false); // 14: ThisIsYou (false for creatures)
    buf.write_bit(false); // 15: SceneObject
    buf.write_bit(false); // 16: ActivePlayer (false for creatures)
    buf.write_bit(false); // 17: Conversation
    buf.flush_bits();

    // ── MovementUpdate block ───────────────────────────────
    write_movement_update(buf, guid, movement);

    // PauseTimes count
    buf.write_int32(0);

    if has_vehicle {
        buf.write_uint32(create_data.vehicle_id);
        buf.write_float(movement.position.orientation);
    }

    if has_anim_kit {
        buf.write_uint16(create_data.ai_anim_kit_id);
        buf.write_uint16(create_data.movement_anim_kit_id);
        buf.write_uint16(create_data.melee_anim_kit_id);
    }

    if let Some(info) = smooth_phasing {
        write_smooth_phasing_block_like_cpp(buf, info);
    }

    // No ActivePlayer block (bit 16 = false)

    // ── Values block ───────────────────────────────────────
    create_data.write_values_create_with_extras_like_cpp(buf, extras);
}

/// C++ `Object::BuildMovementUpdate` `if (flags.SmoothPhasing)` (`Object.cpp:599-610`).
/// `disabled` is serverside-only and intentionally not serialized on the wire.
pub(in crate::packets::update) fn write_smooth_phasing_block_like_cpp(
    buf: &mut WorldPacket,
    info: wow_entities::SmoothPhasingInfoLikeCpp,
) {
    buf.write_bit(info.replace_active);
    buf.write_bit(info.stop_anim_kits);
    buf.write_bit(info.replace_object.is_some());
    buf.flush_bits();
    if let Some(replace_guid) = info.replace_object {
        buf.write_packed_guid(&replace_guid);
    }
}

pub(in crate::packets::update) fn write_stationary_world_object_create_prefix_like_cpp(
    buf: &mut WorldPacket,
    guid: &ObjectGuid,
    type_id: TypeId,
    position: Position,
    smooth_phasing: Option<wow_entities::SmoothPhasingInfoLikeCpp>,
    scene_object: bool,
    conversation_texture_kit_id: Option<u32>,
) {
    write_stationary_world_object_create_prefix_with_type_like_cpp(
        buf,
        UpdateType::CreateObject,
        guid,
        type_id,
        position,
        smooth_phasing,
        scene_object,
        conversation_texture_kit_id,
    );
}

#[allow(clippy::too_many_arguments)]
pub(in crate::packets::update) fn write_stationary_world_object_create_prefix_with_type_like_cpp(
    buf: &mut WorldPacket,
    update_type: UpdateType,
    guid: &ObjectGuid,
    type_id: TypeId,
    position: Position,
    smooth_phasing: Option<wow_entities::SmoothPhasingInfoLikeCpp>,
    scene_object: bool,
    conversation_texture_kit_id: Option<u32>,
) {
    buf.write_uint8(update_type as u8);
    buf.write_packed_guid(guid);
    buf.write_uint8(type_id as u8);

    buf.write_bit(false); // NoBirthAnim
    buf.write_bit(false); // EnablePortals
    buf.write_bit(false); // PlayHoverAnim
    buf.write_bit(false); // MovementUpdate
    buf.write_bit(false); // MovementTransport
    buf.write_bit(true); // Stationary
    buf.write_bit(false); // CombatVictim
    buf.write_bit(false); // ServerTime
    buf.write_bit(false); // Vehicle
    buf.write_bit(false); // AnimKit
    buf.write_bit(false); // Rotation
    buf.write_bit(false); // AreaTrigger
    buf.write_bit(false); // GameObject
    buf.write_bit(smooth_phasing.is_some()); // SmoothPhasing
    buf.write_bit(false); // ThisIsYou
    buf.write_bit(scene_object); // SceneObject
    buf.write_bit(false); // ActivePlayer
    buf.write_bit(conversation_texture_kit_id.is_some()); // Conversation
    buf.flush_bits();

    buf.write_uint32(0); // PauseTimes count
    buf.write_float(position.x);
    buf.write_float(position.y);
    buf.write_float(position.z);
    buf.write_float(position.orientation);

    if let Some(info) = smooth_phasing {
        write_smooth_phasing_block_like_cpp(buf, info);
    }

    if scene_object {
        buf.write_bit(false); // HasLocalScriptData
        buf.write_bit(false); // HasPetBattleFullUpdate
        buf.flush_bits();
    }

    if let Some(texture_kit_id) = conversation_texture_kit_id {
        let has_texture_kit = texture_kit_id != 0;
        buf.write_bit(has_texture_kit);
        if has_texture_kit {
            buf.write_uint32(texture_kit_id);
        }
        buf.flush_bits();
    }
}
