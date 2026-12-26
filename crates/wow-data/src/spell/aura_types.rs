//! `aura_types` constants, moved out of the spell module root under #646.
//!
//! Every value is unchanged.

pub const SPELL_AURA_CONTROL_VEHICLE: i32 = 236;
/// C++ `AuraType::SPELL_AURA_NONE` (`SpellAuraDefines.h:95`).
pub const SPELL_AURA_NONE: i32 = 0;
/// C++ `AuraType::SPELL_AURA_DUMMY` (`SpellAuraDefines.h:99`).
pub const SPELL_AURA_DUMMY: i32 = 4;
/// C++ `AuraType::SPELL_AURA_SCHOOL_ABSORB`.
pub const SPELL_AURA_SCHOOL_ABSORB: i32 = 69;
/// C++ `AuraType::SPELL_AURA_MANA_SHIELD` (`SpellAuraDefines.h:192`), resolved
/// by `Unit::CalcAbsorbResist`'s mana-shield loop (`Unit.cpp:1886-1930`).
pub const SPELL_AURA_MANA_SHIELD: i32 = 97;
/// C++ `AuraType::SPELL_AURA_MOD_TARGET_ABSORB_SCHOOL`
/// (`SpellAuraDefines.h:289`): the attacker-side modifier that reduces how much
/// of a hit a school-absorb shield may take (`Unit.cpp:1803-1811`).
pub const SPELL_AURA_MOD_TARGET_ABSORB_SCHOOL: i32 = 194;
pub const SPELL_AURA_SCHOOL_IMMUNITY: i32 = 39;
pub const SPELL_AURA_DUMMY_ABSORB: i32 = 3;
pub const SPELL_AURA_PERIODIC_DAMAGE: i32 = 3;
pub const SPELL_AURA_MOD_CONFUSE: i32 = 5;
pub const SPELL_AURA_MOD_FEAR: i32 = 7;
pub const SPELL_AURA_PERIODIC_HEAL: i32 = 8;
pub const SPELL_AURA_MOD_THREAT: i32 = 10;
pub const SPELL_AURA_MOD_TAUNT: i32 = 11;
pub const SPELL_AURA_MOD_STUN: i32 = 12;
pub const SPELL_AURA_MOD_DAMAGE_DONE: i32 = 13;
pub const SPELL_AURA_MOD_DAMAGE_TAKEN: i32 = 14;
/// C++ `AuraType::SPELL_AURA_DAMAGE_SHIELD` (`SpellAuraDefines.h:110`),
/// implemented in `Unit::DoAttackDamage` (`Unit.cpp:1546-1592`).
pub const SPELL_AURA_DAMAGE_SHIELD: i32 = 15;
pub const SPELL_AURA_MOD_STEALTH: i32 = 16;
pub const SPELL_AURA_MOD_STEALTH_DETECT: i32 = 17;
pub const SPELL_AURA_MOD_INVISIBILITY: i32 = 18;
/// C++ `AuraType::SPELL_AURA_OBS_MOD_HEALTH` (`SpellAuraDefines.h:115`).
pub const SPELL_AURA_OBS_MOD_HEALTH: i32 = 20;
/// C++ `AuraType::SPELL_AURA_OBS_MOD_POWER` (`SpellAuraDefines.h:116`).
pub const SPELL_AURA_OBS_MOD_POWER: i32 = 21;
pub const SPELL_AURA_MOD_RESISTANCE: i32 = 22;
/// C++ `AuraType::SPELL_AURA_PERIODIC_TRIGGER_SPELL` (`SpellAuraDefines.h:118`).
pub const SPELL_AURA_PERIODIC_TRIGGER_SPELL: i32 = 23;
/// C++ `AuraType::SPELL_AURA_PERIODIC_ENERGIZE` (`SpellAuraDefines.h:119`).
pub const SPELL_AURA_PERIODIC_ENERGIZE: i32 = 24;
/// C++ `AuraType::SPELL_AURA_MOD_PACIFY` (`SpellAuraDefines.h:120`).
pub const SPELL_AURA_MOD_PACIFY: i32 = 25;
/// C++ `AuraType::SPELL_AURA_MOD_CRITICAL_HEALING_AMOUNT` (`SpellAuraDefines.h:145`).
pub const SPELL_AURA_MOD_CRITICAL_HEALING_AMOUNT: i32 = 50;
/// C++ `AuraType::SPELL_AURA_PERIODIC_LEECH` (`SpellAuraDefines.h:148`).
pub const SPELL_AURA_PERIODIC_LEECH: i32 = 53;
/// C++ `AuraType::SPELL_AURA_MOD_PACIFY_SILENCE` (`SpellAuraDefines.h:155`).
pub const SPELL_AURA_MOD_PACIFY_SILENCE: i32 = 60;
/// C++ `AuraType::SPELL_AURA_PERIODIC_HEALTH_FUNNEL` (`SpellAuraDefines.h:157`).
pub const SPELL_AURA_PERIODIC_HEALTH_FUNNEL: i32 = 62;
/// C++ `AuraType::SPELL_AURA_MOD_ADDITIONAL_POWER_COST` (`SpellAuraDefines.h:158`).
pub const SPELL_AURA_MOD_ADDITIONAL_POWER_COST: i32 = 63;
/// C++ `AuraType::SPELL_AURA_PERIODIC_MANA_LEECH` (`SpellAuraDefines.h:159`).
pub const SPELL_AURA_PERIODIC_MANA_LEECH: i32 = 64;
/// C++ `AuraType::SPELL_AURA_POWER_BURN` (`SpellAuraDefines.h:257`).
pub const SPELL_AURA_POWER_BURN: i32 = 162;
/// C++ `AuraType::SPELL_AURA_PERIODIC_TRIGGER_SPELL_WITH_VALUE` (`SpellAuraDefines.h:322`).
pub const SPELL_AURA_PERIODIC_TRIGGER_SPELL_WITH_VALUE: i32 = 227;
/// C++ `AuraType::SPELL_AURA_MOD_BASE_RESISTANCE` (`SpellAuraDefines.h:178`):
/// flat resistance added through the `TOTAL_VALUE` unit modifier, the same
/// route as `SPELL_AURA_MOD_RESISTANCE`.
pub const SPELL_AURA_MOD_BASE_RESISTANCE: i32 = 83;
/// C++ `AuraType::SPELL_AURA_MOD_RESISTANCE_PCT` (`SpellAuraDefines.h:196`):
/// `TOTAL_PCT` resistance multiplier selected by the school mask.
pub const SPELL_AURA_MOD_RESISTANCE_PCT: i32 = 101;
/// C++ `AuraType::SPELL_AURA_MOD_BASE_RESISTANCE_PCT`
/// (`SpellAuraDefines.h:237`): `BASE_PCT` resistance multiplier.
pub const SPELL_AURA_MOD_BASE_RESISTANCE_PCT: i32 = 142;
/// C++ `AuraType::SPELL_AURA_REDUCE_PUSHBACK` (`SpellAuraDefines.h:244`).
pub const SPELL_AURA_REDUCE_PUSHBACK: i32 = 149;
/// C++ `AuraType::SPELL_AURA_MOD_RESISTANCE_OF_STAT_PERCENT`
/// (`SpellAuraDefines.h:277`): percentage of the `MiscValueB` stat added as
/// resistance for the schools in `MiscValue`.
pub const SPELL_AURA_MOD_RESISTANCE_OF_STAT_PERCENT: i32 = 182;
/// C++ `AuraType::SPELL_AURA_MOD_BONUS_ARMOR_PCT` (`SpellAuraDefines.h:561`):
/// final multiplier on bonus armor.
pub const SPELL_AURA_MOD_BONUS_ARMOR_PCT: i32 = 466;
pub const SPELL_AURA_MOD_ROOT: i32 = 26;
pub const SPELL_AURA_MOD_SILENCE: i32 = 27;
pub const SPELL_AURA_MOD_STAT: i32 = 29;
pub const SPELL_AURA_REFLECT_SPELLS: i32 = 28;
pub const SPELL_AURA_MOD_INCREASE_SPEED: i32 = 31;
pub const SPELL_AURA_MOD_INCREASE_MOUNTED_SPEED: i32 = 32;
pub const SPELL_AURA_MOD_DECREASE_SPEED: i32 = 33;
pub const SPELL_AURA_MOD_INCREASE_HEALTH: i32 = 34;
pub const SPELL_AURA_MOD_SHAPESHIFT: i32 = 36;
pub const SPELL_AURA_DAMAGE_IMMUNITY: i32 = 40;
/// C++ `AuraType::SPELL_AURA_DISPEL_IMMUNITY` (`SpellAuraDefines.h:136`).
pub const SPELL_AURA_DISPEL_IMMUNITY: i32 = 41;
pub const SPELL_AURA_PROC_TRIGGER_SPELL: i32 = 42;
pub const SPELL_AURA_PROC_TRIGGER_DAMAGE: i32 = 43;
/// C++ `AuraType::SPELL_AURA_MOD_PARRY_PERCENT` (`SpellAuraDefines.h:173`):
/// flat parry percentage fed into `Player::UpdateParryPercentage`.
pub const SPELL_AURA_MOD_PARRY_PERCENT: i32 = 47;
/// C++ `AuraType::SPELL_AURA_MOD_DODGE_PERCENT` (`SpellAuraDefines.h:175`):
/// flat dodge percentage fed into `Player::UpdateDodgePercentage`.
pub const SPELL_AURA_MOD_DODGE_PERCENT: i32 = 49;
pub const SPELL_AURA_MOD_BLOCK_PERCENT: i32 = 51;
pub const SPELL_AURA_MOD_WEAPON_CRIT_PERCENT: i32 = 52;
pub const SPELL_AURA_MOD_HIT_CHANCE: i32 = 54;
/// C++ `AuraType::SPELL_AURA_MOD_SPELL_HIT_CHANCE` (`SpellAuraDefines.h:150`).
pub const SPELL_AURA_MOD_SPELL_HIT_CHANCE: i32 = 55;
pub const SPELL_AURA_TRANSFORM: i32 = 56;
pub const SPELL_AURA_MOD_SPELL_CRIT_CHANCE: i32 = 57;
/// C++ `AuraType::SPELL_AURA_MOD_CRIT_PCT` (`SpellAuraDefines.h:385`): flat
/// critical percentage added to every weapon and spell critical chance.
pub const SPELL_AURA_MOD_CRIT_PCT: i32 = 290;
pub const SPELL_AURA_MOD_INCREASE_SWIM_SPEED: i32 = 58;
pub const SPELL_AURA_GHOST: i32 = 95;
pub const SPELL_AURA_MOD_SCALE: i32 = 61;
/// C++ `AuraType::SPELL_AURA_FEIGN_DEATH` (`SpellAuraDefines.h:161`).
pub const SPELL_AURA_FEIGN_DEATH: i32 = 66;
/// C++ `AuraType::SPELL_AURA_MOD_DISARM` (`SpellAuraDefines.h:162`).
pub const SPELL_AURA_MOD_DISARM: i32 = 67;
/// C++ `AuraType::SPELL_AURA_MOD_UNATTACKABLE` (`SpellAuraDefines.h:188`).
pub const SPELL_AURA_MOD_UNATTACKABLE: i32 = 93;
/// C++ `AuraType::SPELL_AURA_WATER_WALK` (`SpellAuraDefines.h:199`).
pub const SPELL_AURA_WATER_WALK: i32 = 104;
/// C++ `AuraType::SPELL_AURA_FEATHER_FALL` (`SpellAuraDefines.h:200`).
pub const SPELL_AURA_FEATHER_FALL: i32 = 105;
/// C++ `AuraType::SPELL_AURA_HOVER` (`SpellAuraDefines.h:201`).
pub const SPELL_AURA_HOVER: i32 = 106;
/// C++ `AuraType::SPELL_AURA_SET_FFA_PVP` (`SpellAuraDefines.h:264`).
pub const SPELL_AURA_SET_FFA_PVP: i32 = 169;
/// C++ `AuraType::SPELL_AURA_ARENA_PREPARATION` (`SpellAuraDefines.h:310`).
pub const SPELL_AURA_ARENA_PREPARATION: i32 = 215;
/// C++ `AuraType::SPELL_AURA_MOD_SCALE_2` (`SpellAuraDefines.h:334`).
pub const SPELL_AURA_MOD_SCALE_2: i32 = 239;
/// C++ `AuraType::SPELL_AURA_CLONE_CASTER` (`SpellAuraDefines.h:342`).
pub const SPELL_AURA_CLONE_CASTER: i32 = 247;
/// C++ `AuraType::SPELL_AURA_KEYBOUND_OVERRIDE` (`SpellAuraDefines.h:501`).
pub const SPELL_AURA_KEYBOUND_OVERRIDE: i32 = 406;
/// C++ `AuraType::SPELL_AURA_MOD_DISARM_OFFHAND` (`SpellAuraDefines.h:349`).
pub const SPELL_AURA_MOD_DISARM_OFFHAND: i32 = 254;
/// C++ `AuraType::SPELL_AURA_MOD_DISARM_RANGED` (`SpellAuraDefines.h:373`).
pub const SPELL_AURA_MOD_DISARM_RANGED: i32 = 278;
pub const SPELL_AURA_MOD_CASTING_SPEED_NOT_STACK: i32 = 65;
/// C++ `AuraType::SPELL_AURA_HASTE_SPELLS` (`SpellAuraDefines.h:287`), handled
/// like `SPELL_AURA_MOD_CASTING_SPEED_NOT_STACK` for the cast time.
pub const SPELL_AURA_HASTE_SPELLS: i32 = 216;
pub const SPELL_AURA_MOD_POWER_COST_SCHOOL_PCT: i32 = 72;
/// C++ `AuraType::SPELL_AURA_MOD_POWER_COST_SCHOOL` (`SpellAuraDefines.h:168`).
pub const SPELL_AURA_MOD_POWER_COST_SCHOOL: i32 = 73;
pub const SPELL_AURA_REFLECT_SPELLS_SCHOOL: i32 = 74;
pub const SPELL_AURA_MECHANIC_IMMUNITY: i32 = 77;
/// C++ `AuraType::SPELL_AURA_MECHANIC_IMMUNITY_MASK` (`SpellAuraDefines.h:242`).
pub const SPELL_AURA_MECHANIC_IMMUNITY_MASK: i32 = 147;
pub const SPELL_AURA_MOUNTED: i32 = 78;
pub const SPELL_AURA_MOD_DAMAGE_PERCENT_DONE: i32 = 79;
/// C++ `AuraType::SPELL_AURA_MOD_OFFHAND_DAMAGE_PCT`
/// (`SpellAuraEffects.cpp:4550-4559`): the offhand percentage operation
/// multiplies by the sum of these amounts, without adding one.
pub const SPELL_AURA_MOD_OFFHAND_DAMAGE_PCT: i32 = 122;
/// C++ `AuraType::SPELL_AURA_MOD_PERCENT_STAT`.
pub const SPELL_AURA_MOD_PERCENT_STAT: i32 = 80;
/// C++ `AuraType::SPELL_AURA_SPLIT_DAMAGE_PCT` (`SpellAuraDefines.h:176`),
/// consumed after school and mana absorbs by `Unit::CalcAbsorbResist`
/// (`Unit.cpp:1958-2015`).
pub const SPELL_AURA_SPLIT_DAMAGE_PCT: i32 = 81;
/// C++ `AuraType::SPELL_AURA_MOD_REGEN` (`SpellAuraDefines.h:179`).
pub const SPELL_AURA_MOD_REGEN: i32 = 84;
pub const SPELL_AURA_MOD_DAMAGE_PERCENT_TAKEN: i32 = 87;

/// C++ `SPELL_AURA_MOD_MECHANIC_DAMAGE_TAKEN_PERCENT`
/// (`SpellAuraEffects.cpp:326`, index 255), read by
/// `Unit::SpellDamageBonusTaken` (`Unit.cpp:6783-6791`).
pub const SPELL_AURA_MOD_MECHANIC_DAMAGE_TAKEN_PERCENT: i32 = 255;

/// C++ `AuraType::SPELL_AURA_MOD_PERIODIC_DAMAGE_TAKEN`
/// (`SpellAuraDefines.h:390`, index 295), read by
/// `Unit::SpellDamageBonusTaken` (`Unit.cpp:6831-6837`) when `damagetype == DOT`.
pub const SPELL_AURA_MOD_PERIODIC_DAMAGE_TAKEN: i32 = 295;

/// C++ `SPELL_AURA_MOD_DAMAGE_TAKEN_FROM_CASTER_BY_LABEL`
/// (`SpellAuraEffects.cpp:578`, index 507), read by
/// `Unit::SpellDamageBonusTaken` (`Unit.cpp:6830-6835`).
pub const SPELL_AURA_MOD_DAMAGE_TAKEN_FROM_CASTER_BY_LABEL: i32 = 507;
/// C++ `AuraType::SPELL_AURA_MOD_HEALTH_REGEN_PERCENT` (`SpellAuraDefines.h:183`).
pub const SPELL_AURA_MOD_HEALTH_REGEN_PERCENT: i32 = 88;
pub const SPELL_AURA_PERIODIC_DAMAGE_PERCENT: i32 = 89;
pub const SPELL_AURA_MOD_DETECT_RANGE: i32 = 91;
pub const SPELL_AURA_SPELL_MAGNET: i32 = 96;
pub const SPELL_AURA_MOD_ATTACK_POWER: i32 = 99;
/// C++ `AuraType::SPELL_AURA_MOD_RANGED_ATTACK_POWER`
/// (`SpellAuraDefines.h:219`): flat ranged attack power, skipped for
/// `CLASSMASK_WAND_USERS`.
pub const SPELL_AURA_MOD_RANGED_ATTACK_POWER: i32 = 124;
pub const SPELL_AURA_ADD_FLAT_MODIFIER: i32 = 107;
pub const SPELL_AURA_ADD_PCT_MODIFIER: i32 = 108;
pub const SPELL_AURA_MOD_POWER_REGEN: i32 = 85;
pub const SPELL_AURA_MOD_POWER_REGEN_PERCENT: i32 = 110;
pub const SPELL_AURA_INTERCEPT_MELEE_RANGED_ATTACKS: i32 = 111;
pub const SPELL_AURA_OVERRIDE_CLASS_SCRIPTS: i32 = 112;
/// C++ `AuraType::SPELL_AURA_MOD_REGEN_DURING_COMBAT` (`SpellAuraDefines.h:211`).
pub const SPELL_AURA_MOD_REGEN_DURING_COMBAT: i32 = 116;
pub const SPELL_AURA_MOD_MECHANIC_RESISTANCE: i32 = 117;
pub const SPELL_AURA_RANGED_ATTACK_POWER_ATTACKER_BONUS: i32 = 127;
/// C++ `AuraType::SPELL_AURA_MELEE_ATTACK_POWER_ATTACKER_BONUS`
/// (`SpellAuraDefines.h:260`).
pub const SPELL_AURA_MELEE_ATTACK_POWER_ATTACKER_BONUS: i32 = 165;
pub const SPELL_AURA_MOD_SPEED_ALWAYS: i32 = 129;
pub const SPELL_AURA_MOD_INCREASE_HEALTH_PERCENT: i32 = 133;
pub const SPELL_AURA_MOD_MANA_REGEN_INTERRUPT: i32 = 134;
pub const SPELL_AURA_MOD_MOUNTED_SPEED_ALWAYS: i32 = 130;
pub const SPELL_AURA_MOD_TOTAL_STAT_PERCENTAGE: i32 = 137;
/// C++ `AuraType::SPELL_AURA_NO_PVP_CREDIT`.
pub const SPELL_AURA_NO_PVP_CREDIT: i32 = 159;
/// C++ `AuraType::SPELL_AURA_MOD_ATTACKSPEED` (`SpellAuraDefines.h:104`):
/// `AuraEffect::HandleModAttackSpeed` (`SpellAuraEffects.cpp:4353-4361`) scales
/// the main-hand attack time.
pub const SPELL_AURA_MOD_ATTACKSPEED: i32 = 9;
pub const SPELL_AURA_MOD_MELEE_HASTE: i32 = 138;
pub const SPELL_AURA_FORCE_REACTION: i32 = 139;
pub const SPELL_AURA_MOD_RANGED_HASTE: i32 = 140;
pub const SPELL_AURA_MOD_DETECTED_RANGE: i32 = 152;
pub const SPELL_AURA_MOD_REPUTATION_GAIN: i32 = 156;
/// C++ `AuraType::SPELL_AURA_MOD_HEALTH_REGEN_IN_COMBAT` (`SpellAuraDefines.h:256`).
pub const SPELL_AURA_MOD_HEALTH_REGEN_IN_COMBAT: i32 = 161;
pub const SPELL_AURA_MOD_ATTACK_POWER_PCT: i32 = 166;
/// C++ `AuraType::SPELL_AURA_MOD_DAMAGE_DONE_CREATURE`
/// (`SpellAuraDefines.h:154`): `Unit::MeleeDamageBonusDone` (`Unit.cpp:7568`)
/// adds the effect amount whose `GetMiscValue` intersects the victim's creature
/// type mask.
pub const SPELL_AURA_MOD_DAMAGE_DONE_CREATURE: i32 = 59;
/// C++ `AuraType::SPELL_AURA_MOD_MELEE_ATTACK_POWER_VERSUS`
/// (`SpellAuraDefines.h:197`): the melee attack-power bonus by creature type
/// (`Unit.cpp:7584`).
pub const SPELL_AURA_MOD_MELEE_ATTACK_POWER_VERSUS: i32 = 102;
/// C++ `AuraType::SPELL_AURA_MOD_RANGED_ATTACK_POWER_VERSUS`
/// (`SpellAuraDefines.h:226`): the ranged attack-power bonus by creature type
/// (`Unit.cpp:7580`).
pub const SPELL_AURA_MOD_RANGED_ATTACK_POWER_VERSUS: i32 = 131;
/// C++ `AuraType::SPELL_AURA_MOD_RANGED_ATTACK_POWER_PCT`
/// (`SpellAuraDefines.h:262`): ranged attack power percentage, skipped for
/// `CLASSMASK_WAND_USERS`.
pub const SPELL_AURA_MOD_RANGED_ATTACK_POWER_PCT: i32 = 167;
/// C++ `AuraType::SPELL_AURA_MOD_POWER_DISPLAY` (`SpellAuraDefines.h:274`):
/// `Unit::CalculateDisplayPowerType` (`Unit.cpp:5568-5573`) selects the
/// displayed power type from the first active effect's `GetMiscValue`.
pub const SPELL_AURA_MOD_POWER_DISPLAY: i32 = 179;
pub const SPELL_AURA_MOD_SPEED_NOT_STACK: i32 = 171;
pub const SPELL_AURA_MOD_MOUNTED_SPEED_NOT_STACK: i32 = 172;
pub const SPELL_AURA_MOD_ATTACKER_MELEE_HIT_CHANCE: i32 = 184;
pub const SPELL_AURA_MOD_CRIT_CHANCE_VERSUS_TARGET_HEALTH: i32 = 183;
/// C++ `AuraType::SPELL_AURA_MOD_CRIT_DAMAGE_BONUS` (`SpellAuraDefines.h:258`).
pub const SPELL_AURA_MOD_CRIT_DAMAGE_BONUS: i32 = 163;
/// C++ `AuraType::SPELL_AURA_SHARE_DAMAGE_PCT` (`SpellAuraDefines.h:395`),
/// consumed by `Unit::DealDamage` (`Unit.cpp:833-856`).
pub const SPELL_AURA_SHARE_DAMAGE_PCT: i32 = 300;
pub const SPELL_AURA_MOD_CRIT_CHANCE_FOR_CASTER: i32 = 306;
/// C++ `AuraType::SPELL_AURA_FORCE_WEATHER` (`SpellAuraDefines.h:426`),
/// checked by `Map::SendZoneWeather` (`Map.cpp:3853`).
pub const SPELL_AURA_FORCE_WEATHER: i32 = 331;
pub const SPELL_AURA_MOD_ATTACKER_MELEE_CRIT_CHANCE: i32 = 187;
pub const SPELL_AURA_MOD_ATTACKER_SPELL_AND_WEAPON_CRIT_CHANCE: i32 = 197;
pub const SPELL_AURA_MOD_COMBAT_RESULT_CHANCE: i32 = 248;
pub const SPELL_AURA_MOD_ENEMY_DODGE: i32 = 251;
pub const SPELL_AURA_USE_NORMAL_MOVEMENT_SPEED: i32 = 191;
pub const SPELL_AURA_MOD_MELEE_RANGED_HASTE: i32 = 192;
/// C++ `AuraType::SPELL_AURA_MELEE_SLOW` (`SpellAuraDefines.h:288`):
/// `AuraEffect::HandleModCombatSpeedPct` (`SpellAuraEffects.cpp:4330-4351`)
/// scales every attack time (and the cast time).
pub const SPELL_AURA_MELEE_SLOW: i32 = 193;
/// C++ `AuraType::SPELL_AURA_MOD_MELEE_HASTE_2` (`SpellAuraDefines.h:312`),
/// handled like `SPELL_AURA_MOD_MELEE_HASTE`.
pub const SPELL_AURA_MOD_MELEE_HASTE_2: i32 = 217;
/// C++ `AuraType::SPELL_AURA_MOD_SPEED_SLOW_ALL` (`SpellAuraDefines.h:347`),
/// handled like `SPELL_AURA_MELEE_SLOW`.
pub const SPELL_AURA_MOD_SPEED_SLOW_ALL: i32 = 252;
/// C++ `AuraType::SPELL_AURA_MOD_MELEE_RANGED_HASTE_2`
/// (`SpellAuraDefines.h:437`), handled like `SPELL_AURA_MOD_MELEE_RANGED_HASTE`.
pub const SPELL_AURA_MOD_MELEE_RANGED_HASTE_2: i32 = 342;
/// C++ `AuraType::SPELL_AURA_MOD_XP_PCT`.
pub const SPELL_AURA_MOD_XP_PCT: i32 = 200;
pub const SPELL_AURA_FLY: i32 = 201;
pub const SPELL_AURA_MOD_INCREASE_VEHICLE_FLIGHT_SPEED: i32 = 206;
pub const SPELL_AURA_MOD_INCREASE_MOUNTED_FLIGHT_SPEED: i32 = 207;
pub const SPELL_AURA_MOD_INCREASE_FLIGHT_SPEED: i32 = 208;
pub const SPELL_AURA_MOD_MOUNTED_FLIGHT_SPEED_ALWAYS: i32 = 209;
pub const SPELL_AURA_MOD_FLIGHT_SPEED_NOT_STACK: i32 = 211;
pub const SPELL_AURA_ADD_PCT_MODIFIER_BY_SPELL_LABEL: i32 = 218;
pub const SPELL_AURA_MOD_MANA_REGEN_FROM_STAT: i32 = 219;
pub const SPELL_AURA_MOD_DETAUNT: i32 = 221;
pub const SPELL_AURA_PERIODIC_DUMMY: i32 = 226;
pub const SPELL_AURA_PROC_TRIGGER_SPELL_WITH_VALUE: i32 = 231;
pub const SPELL_AURA_MOD_EXPERTISE: i32 = 240;
/// C++ `AuraType::SPELL_AURA_PREVENT_REGENERATE_POWER` (`SpellAuraDefines.h:389`).
/// Its effect amount is the `Powers` value whose regeneration it blocks.
pub const SPELL_AURA_PREVENT_REGENERATE_POWER: i32 = 294;
pub const SPELL_AURA_ABILITY_IGNORE_AURASTATE: i32 = 262;
pub const SPELL_AURA_MOD_SCHOOL_MASK_DAMAGE_FROM_CASTER: i32 = 270;
pub const SPELL_AURA_MOD_SPELL_DAMAGE_FROM_CASTER: i32 = 271;
pub const SPELL_AURA_PROVIDE_SPELL_FOCUS: i32 = 281;
/// C++ `AuraType::SPELL_AURA_PREVENT_DURABILITY_LOSS` (`SpellAuraDefines.h:384`).
pub const SPELL_AURA_PREVENT_DURABILITY_LOSS: i32 = 289;
pub const SPELL_AURA_MOD_MINIMUM_SPEED: i32 = 305;
/// C++ `SPELL_AURA_PREVENT_RESURRECTION` (`SpellAuraDefines.h:409`).
pub const SPELL_AURA_PREVENT_RESURRECTION: i32 = 314;
pub const SPELL_AURA_MOD_MELEE_HASTE_3: i32 = 319;
/// C++ `AuraType::SPELL_AURA_MOD_DURABILITY_LOSS` (`SpellAuraDefines.h:433`).
pub const SPELL_AURA_MOD_DURABILITY_LOSS: i32 = 338;
/// C++ `AuraType::SPELL_AURA_MOD_AUTOATTACK_DAMAGE`
/// (`SpellAuraDefines.h:439`): `Unit::MeleeDamageBonusDone` (`Unit.cpp:7620-7627`)
/// adds each active effect's percentage to the auto-attack damage.
pub const SPELL_AURA_MOD_AUTOATTACK_DAMAGE: i32 = 344;
/// C++ `AuraType::SPELL_AURA_BYPASS_ARMOR_FOR_CASTER`
/// (`SpellAuraDefines.h:440`): `Unit::CalcArmorReducedDamage` (`Unit.cpp:1631-1637`)
/// shrinks the victim's armour for the caster's own attacks by
/// `CalculatePct(armor, 100 - min(sum, 100))`.
pub const SPELL_AURA_BYPASS_ARMOR_FOR_CASTER: i32 = 345;
pub const SPELL_AURA_MOD_MONEY_GAIN: i32 = 348;
pub const SPELL_AURA_MOD_SPEED_NO_CONTROL: i32 = 373;
pub const SPELL_AURA_MOD_MANA_REGEN_PCT: i32 = 379;
pub const SPELL_AURA_SCHOOL_HEAL_ABSORB: i32 = 301;
pub const SPELL_AURA_IGNORE_SPELL_COOLDOWN: i32 = 383;
/// C++ `AuraType::SPELL_AURA_MOD_DAMAGE_DONE_VERSUS_AURASTATE`
/// (`SpellAuraDefines.h:398`): `Unit::SpellDamagePctDone` multiplies spell damage
/// by the aura multiplier when the victim carries the aura state in its
/// `GetMiscValue`.
pub const SPELL_AURA_MOD_DAMAGE_DONE_VERSUS_AURASTATE: i32 = 303;
/// C++ `AuraType::SPELL_AURA_MOD_DAMAGE_DONE_VERSUS`
/// (`SpellAuraDefines.h:263`): `Unit::SpellDamagePctDone` multiplies spell damage
/// by the aura multiplier matching the victim's creature type bit
/// (`Unit::GetCreatureTypeMask`, `Unit.cpp:8796-8800`).
pub const SPELL_AURA_MOD_DAMAGE_DONE_VERSUS: i32 = 168;
/// C++ `AuraType::SPELL_AURA_MOD_DAMAGE_PERCENT_DONE_BY_TARGET_AURA_MECHANIC`
/// (`SpellAuraDefines.h:344`): `Unit::SpellDamagePctDone` (`Unit.cpp:6734-6740`)
/// multiplies spell damage when the victim carries any aura whose mechanic
/// matches this effect's `GetMiscValue` (`Unit::HasAuraWithMechanic`,
/// `Unit.cpp:4714-4729`).
pub const SPELL_AURA_MOD_DAMAGE_PERCENT_DONE_BY_TARGET_AURA_MECHANIC: i32 = 249;
/// C++ `AuraType::SPELL_AURA_MOD_DAMAGE_DONE_FOR_MECHANIC`
/// (`SpellAuraDefines.h:371`): `Unit::SpellDamagePctDone` (`Unit.cpp:6742-6746`)
/// adds the summed percentage of every aura whose `GetMiscValue` equals the
/// cast effect's mechanic, falling back to the spell's own mechanic.
pub const SPELL_AURA_MOD_DAMAGE_DONE_FOR_MECHANIC: i32 = 276;
/// C++ `AuraType::SPELL_AURA_MOD_HEALING_DONE_PCT_VERSUS_TARGET_HEALTH`
/// (`SpellAuraDefines.h:449`): `Unit::SpellHealingPctDone` (`Unit.cpp:7224-7227`)
/// scales healing done by the target's missing health percentage.
pub const SPELL_AURA_MOD_HEALING_DONE_PCT_VERSUS_TARGET_HEALTH: i32 = 354;
/// C++ `AuraType::SPELL_AURA_MOD_HEALING_PCT` (`SpellAuraDefines.h:213`):
/// `Unit::SpellHealingBonusTaken` (`Unit.cpp:7231-7239`) applies the most
/// positive and most negative active amount to healing the unit receives.
pub const SPELL_AURA_MOD_HEALING_PCT: i32 = 118;
/// C++ `AuraType::SPELL_AURA_MOD_HEALING_RECEIVED` (`SpellAuraDefines.h:378`):
/// multiplicative healing received modifier (e.g. Tree of Life, Guardian Spirit).
pub const SPELL_AURA_MOD_HEALING_RECEIVED: i32 = 283;
/// C++ `AuraType::SPELL_AURA_MOD_HEALING` (`SpellAuraDefines.h:210`): the
/// victim-side flat healing modifier that `Unit::SpellHealingBonusDone`
/// (`Unit.cpp:7123-7124`) adds through
/// `GetTotalAuraModifierByMiscMask`.
pub const SPELL_AURA_MOD_HEALING: i32 = 115;
/// C++ `AuraType::SPELL_AURA_MOD_HEALING_DONE` (`SpellAuraDefines.h:230`):
/// flat healing bonus read by `Unit::SpellBaseHealingBonusDone`
/// (`Unit.cpp:7282-7315`).
pub const SPELL_AURA_MOD_HEALING_DONE: i32 = 135;
/// C++ `AuraType::SPELL_AURA_MOD_HEALING_DONE_PERCENT`
/// (`SpellAuraDefines.h:231`): `HandleModHealingDonePct`
/// (`SpellAuraEffects.cpp:3645-3654`) recomputes
/// `Player::UpdateHealingDonePercentMod` (`StatSystem.cpp:588-599`), the product
/// of `1 + amount/100` published as `ModHealingDonePercent`.
pub const SPELL_AURA_MOD_HEALING_DONE_PERCENT: i32 = 136;
/// C++ `AuraType::SPELL_AURA_MOD_TARGET_RESISTANCE`
/// (`SpellAuraDefines.h:218`): `HandleModTargetResistance`
/// (`SpellAuraEffects.cpp:3507-3530`) adds the amount to
/// `ModTargetPhysicalResistance` when the effect covers
/// `SPELL_SCHOOL_MASK_NORMAL` and to `ModTargetResistance` when it covers the
/// full `SPELL_SCHOOL_MASK_SPELL`.
pub const SPELL_AURA_MOD_TARGET_RESISTANCE: i32 = 123;
/// C++ `AuraType::SPELL_AURA_MOD_AUTOATTACK_CRIT_CHANCE` (`SpellAuraDefines.h:429`):
/// flat auto-attack critical chance, read by `Unit::RollMeleeOutcomeAgainst`.
pub const SPELL_AURA_MOD_AUTOATTACK_CRIT_CHANCE: i32 = 334;
/// C++ `AuraType::SPELL_AURA_IGNORE_DUAL_WIELD_HIT_PENALTY`
/// (`SpellAuraDefines.h:553`): removes `MeleeSpellMissChance`'s +19% dual-wield
/// miss penalty.
pub const SPELL_AURA_IGNORE_DUAL_WIELD_HIT_PENALTY: i32 = 458;

/// C++ `AuraType::SPELL_AURA_MOD_MELEE_DAMAGE_TAKEN` (`SpellAuraDefines.h:220`).
pub const SPELL_AURA_MOD_MELEE_DAMAGE_TAKEN: i32 = 125;
/// C++ `AuraType::SPELL_AURA_MOD_MELEE_DAMAGE_TAKEN_PCT` (`SpellAuraDefines.h:221`).
pub const SPELL_AURA_MOD_MELEE_DAMAGE_TAKEN_PCT: i32 = 126;
/// C++ `AuraType::SPELL_AURA_OVERRIDE_SUMMONED_OBJECT` (`SpellAuraDefines.h:353`):
/// overrides the summoned `GameObject` entry in `Spell::EffectTransmitted`
/// (`SpellEffects.cpp:4394-4402`) when `MiscValue == entry` -> `MiscValueB`.
pub const SPELL_AURA_OVERRIDE_SUMMONED_OBJECT: i32 = 258;
/// C++ `AuraType::SPELL_AURA_MOD_IGNORE_TARGET_RESIST` (`SpellAuraDefines.h:364`).
pub const SPELL_AURA_MOD_IGNORE_TARGET_RESIST: i32 = 269;
/// C++ `AuraType::SPELL_AURA_MOD_MELEE_DAMAGE_FROM_CASTER` (`SpellAuraDefines.h:438`).
pub const SPELL_AURA_MOD_MELEE_DAMAGE_FROM_CASTER: i32 = 343;
/// C++ `AuraType::SPELL_AURA_MOD_SPELL_DAMAGE_OF_STAT_PERCENT`
/// (`SpellAuraDefines.h:269`): `MiscValue` is the school mask and `MiscValueB`
/// the stat.
pub const SPELL_AURA_MOD_SPELL_DAMAGE_OF_STAT_PERCENT: i32 = 174;
/// C++ `AuraType::SPELL_AURA_MOD_SPELL_HEALING_OF_STAT_PERCENT`
/// (`SpellAuraDefines.h:270`): the effect `MiscValue` is the stat index.
pub const SPELL_AURA_MOD_SPELL_HEALING_OF_STAT_PERCENT: i32 = 175;
/// C++ `AuraType::SPELL_AURA_OVERRIDE_SPELL_POWER_BY_AP_PCT`
/// (`SpellAuraDefines.h:461`): `HandleOverrideSpellPowerByAttackPower`
/// (`SpellAuraEffects.cpp:3770-3781`) accumulates
/// `ActivePlayerData::OverrideSpellPowerByAPPercent`, which makes both
/// `SpellBaseDamageBonusDone` and `SpellBaseHealingBonusDone` return a
/// percentage of melee attack power instead of the gear and aura bonuses.
pub const SPELL_AURA_OVERRIDE_SPELL_POWER_BY_AP_PCT: i32 = 366;
/// C++ `AuraType::SPELL_AURA_MOD_VERSATILITY` (`SpellAuraDefines.h:566`):
/// `HandleModVersatilityByPct` (`SpellAuraEffects.cpp:3797-3808`) sums the
/// amounts into `ActivePlayerData::VersatilityBonus`.
pub const SPELL_AURA_MOD_VERSATILITY: i32 = 471;
pub const SPELL_AURA_MOD_BATTLE_PET_XP_PCT: i32 = 420;
/// C++ `AuraType::SPELL_AURA_OVERRIDE_ATTACK_POWER_BY_SP_PCT`
/// (`SpellAuraDefines.h:499`): `AuraEffect::HandleOverrideAttackPowerBySpellPower`
/// (`SpellAuraEffects.cpp:3785-3796`) accumulates each amount into
/// `ActivePlayerData::OverrideAPBySpellPowerPercent` and re-runs
/// `Player::UpdateAttackPowerAndDamage` for both the melee and ranged mods.
pub const SPELL_AURA_OVERRIDE_ATTACK_POWER_BY_SP_PCT: i32 = 404;
pub const SPELL_AURA_MOD_MINIMUM_SPEED_RATE: i32 = 437;
pub const SPELL_AURA_MOD_ROOT_2: i32 = 455;
pub const SPELL_AURA_MOD_RESTED_XP_CONSUMPTION: i32 = 499;
/// C++ `AuraType::SPELL_AURA_CAST_WHILE_WALKING_BY_SPELL_LABEL` (`SpellAuraDefines.h:402`).
pub const SPELL_AURA_CAST_WHILE_WALKING_BY_SPELL_LABEL: i32 = 307;
/// C++ `AuraType::SPELL_AURA_CAST_WHILE_WALKING` (`SpellAuraDefines.h:425`).
pub const SPELL_AURA_CAST_WHILE_WALKING: i32 = 330;
/// C++ `AuraType::SPELL_AURA_CAST_WHILE_WALKING_ALL` (`SpellAuraDefines.h:472`).
pub const SPELL_AURA_CAST_WHILE_WALKING_ALL: i32 = 377;
/// C++ `AuraType::SPELL_AURA_WATER_BREATHING` (`SpellAuraDefines.h:177`).
pub const SPELL_AURA_WATER_BREATHING: i32 = 82;
/// C++ `AuraType::SPELL_AURA_PREVENTS_FLEEING` (`SpellAuraDefines.h:187`).
pub const SPELL_AURA_PREVENTS_FLEEING: i32 = 92;
/// C++ `AuraType::SPELL_AURA_MOD_INCREASE_ENERGY_PERCENT` (`SpellAuraDefines.h:227`).
pub const SPELL_AURA_MOD_INCREASE_ENERGY_PERCENT: i32 = 132;
/// C++ `AuraType::SPELL_AURA_MOD_RANGED_DAMAGE_TAKEN` (`SpellAuraDefines.h:208`).
pub const SPELL_AURA_MOD_RANGED_DAMAGE_TAKEN: i32 = 113;
/// C++ `AuraType::SPELL_AURA_SAFE_FALL` (`SpellAuraDefines.h:239`).
pub const SPELL_AURA_SAFE_FALL: i32 = 144;
/// C++ `AuraType::SPELL_AURA_MOD_AUTOATTACK_RANGE` (`SpellAuraDefines.h:248`).
pub const SPELL_AURA_MOD_AUTOATTACK_RANGE: i32 = 153;
/// C++ `AuraType::SPELL_AURA_MOD_ATTACKER_RANGED_HIT_CHANCE` (`SpellAuraDefines.h:280`).
pub const SPELL_AURA_MOD_ATTACKER_RANGED_HIT_CHANCE: i32 = 185;
/// C++ `AuraType::SPELL_AURA_MOD_RAGE_FROM_DAMAGE_DEALT` (`SpellAuraDefines.h:308`).
pub const SPELL_AURA_MOD_RAGE_FROM_DAMAGE_DEALT: i32 = 213;
/// C++ `AuraType::SPELL_AURA_MOD_AOE_DAMAGE_AVOIDANCE` (`SpellAuraDefines.h:324`).
pub const SPELL_AURA_MOD_AOE_DAMAGE_AVOIDANCE: i32 = 229;
/// C++ `AuraType::SPELL_AURA_MOD_CREATURE_AOE_DAMAGE_AVOIDANCE` (`SpellAuraDefines.h:405`).
pub const SPELL_AURA_MOD_CREATURE_AOE_DAMAGE_AVOIDANCE: i32 = 310;
/// C++ `AuraType::SPELL_AURA_MOD_BLOCK_CRIT_CHANCE` (`SpellAuraDefines.h:348`).
pub const SPELL_AURA_MOD_BLOCK_CRIT_CHANCE: i32 = 253;
/// C++ `AuraType::SPELL_AURA_IGNORE_HIT_DIRECTION` (`SpellAuraDefines.h:383`).
pub const SPELL_AURA_IGNORE_HIT_DIRECTION: i32 = 288;
/// C++ `AuraType::SPELL_AURA_MOD_VENDOR_ITEMS_PRICES` (`SpellAuraDefines.h:432`).
pub const SPELL_AURA_MOD_VENDOR_ITEMS_PRICES: i32 = 337;
/// C++ `AuraType::SPELL_AURA_UNTRACKABLE` (`SpellAuraDefines.h:215`).
pub const SPELL_AURA_UNTRACKABLE: i32 = 120;
/// C++ `AuraType::SPELL_AURA_REMOVE_BARBER_SHOP_COST` (`SpellAuraDefines.h:318`).
pub const SPELL_AURA_REMOVE_BARBER_SHOP_COST: i32 = 223;
/// C++ `AuraType::SPELL_AURA_MOD_MAX_HEALTH` (`SpellAuraDefines.h:325`).
pub const SPELL_AURA_MOD_MAX_HEALTH: i32 = 230;
/// C++ `AuraType::SPELL_AURA_MOD_INCREASE_HEALTH_2` (`SpellAuraDefines.h:345`).
pub const SPELL_AURA_MOD_INCREASE_HEALTH_2: i32 = 250;
/// C++ `AuraType::SPELL_AURA_CAN_TURN_WHILE_FALLING` (`SpellAuraDefines.h:504`).
pub const SPELL_AURA_CAN_TURN_WHILE_FALLING: i32 = 409;
/// C++ `AuraType::SPELL_AURA_MOD_XP_FROM_CREATURE_TYPE` (`SpellAuraDefines.h:542`).
pub const SPELL_AURA_MOD_XP_FROM_CREATURE_TYPE: i32 = 447;
/// C++ `AuraType::SPELL_AURA_IGNORE_MOVEMENT_FORCES` (`SpellAuraDefines.h:554`).
pub const SPELL_AURA_IGNORE_MOVEMENT_FORCES: i32 = 459;
/// C++ `AuraType::SPELL_AURA_MOD_BONUS_ARMOR` (`SpellAuraDefines.h:560`).
pub const SPELL_AURA_MOD_BONUS_ARMOR: i32 = 465;
/// C++ `AuraType::SPELL_AURA_PREVENT_DURABILITY_LOSS_FROM_COMBAT` (`SpellAuraDefines.h:568`).
pub const SPELL_AURA_PREVENT_DURABILITY_LOSS_FROM_COMBAT: i32 = 473;
/// C++ `AuraType::SPELL_AURA_MOD_RANGED_DAMAGE_TAKEN_PCT` (`SpellAuraDefines.h:209`).
pub const SPELL_AURA_MOD_RANGED_DAMAGE_TAKEN_PCT: i32 = 114;
/// C++ `AuraType::SPELL_AURA_MOD_SHIELD_BLOCKVALUE_PCT` (`SpellAuraDefines.h:245`).
pub const SPELL_AURA_MOD_SHIELD_BLOCKVALUE_PCT: i32 = 150;
/// C++ `AuraType::SPELL_AURA_MOD_XP_QUEST_PCT` (`SpellAuraDefines.h:386`).
pub const SPELL_AURA_MOD_XP_QUEST_PCT: i32 = 291;
/// C++ `AuraType::SPELL_AURA_MOD_NO_ACTIONS` (`SpellAuraDefines.h:416`).
pub const SPELL_AURA_MOD_NO_ACTIONS: i32 = 321;
/// C++ `AuraType::SPELL_AURA_MODIFY_FALL_DAMAGE_PCT` (`SpellAuraDefines.h:469`).
pub const SPELL_AURA_MODIFY_FALL_DAMAGE_PCT: i32 = 374;
/// C++ `AuraType::SPELL_AURA_ALLOW_USING_GAMEOBJECTS_WHILE_MOUNTED` (`SpellAuraDefines.h:570`).
pub const SPELL_AURA_ALLOW_USING_GAMEOBJECTS_WHILE_MOUNTED: i32 = 475;
/// C++ `AuraType::SPELL_AURA_DISABLE_INERTIA` (`SpellAuraDefines.h:601`).
pub const SPELL_AURA_DISABLE_INERTIA: i32 = 506;
/// C++ `AuraType::SPELL_AURA_IGNORE_SPELL_CREATURE_TYPE_REQUIREMENTS` (`SpellAuraDefines.h:631`).
pub const SPELL_AURA_IGNORE_SPELL_CREATURE_TYPE_REQUIREMENTS: i32 = 536;
/// C++ `AuraType::SPELL_AURA_ALLOW_MOUNT_IN_COMBAT` (`SpellAuraDefines.h:634`).
pub const SPELL_AURA_ALLOW_MOUNT_IN_COMBAT: i32 = 539;
/// C++ `AuraType::SPELL_AURA_MOD_WATER_BREATHING` (`SpellAuraDefines.h:250`).
pub const SPELL_AURA_MOD_WATER_BREATHING: i32 = 155;
/// C++ `AuraType::SPELL_AURA_MOD_HONOR_GAIN_PCT` (`SpellAuraDefines.h:307`).
pub const SPELL_AURA_MOD_HONOR_GAIN_PCT: i32 = 212;
/// C++ `AuraType::SPELL_AURA_REMOVE_TRANSMOG_COST` (`SpellAuraDefines.h:317`).
pub const SPELL_AURA_REMOVE_TRANSMOG_COST: i32 = 222;
/// C++ `AuraType::SPELL_AURA_MOD_BASE_HEALTH_PCT` (`SpellAuraDefines.h:377`).
pub const SPELL_AURA_MOD_BASE_HEALTH_PCT: i32 = 282;
/// C++ `AuraType::SPELL_AURA_MOD_BASE_MANA_PCT` (`SpellAuraDefines.h:514`).
pub const SPELL_AURA_MOD_BASE_MANA_PCT: i32 = 419;
/// C++ `AuraType::SPELL_AURA_MOD_ENVIRONMENTAL_DAMAGE_TAKEN` (`SpellAuraDefines.h:531`).
pub const SPELL_AURA_MOD_ENVIRONMENTAL_DAMAGE_TAKEN: i32 = 436;
/// C++ `AuraType::SPELL_AURA_MOD_MOVEMENT_FORCE_MAGNITUDE` (`SpellAuraDefines.h:580`).
pub const SPELL_AURA_MOD_MOVEMENT_FORCE_MAGNITUDE: i32 = 485;
/// C++ `AuraType::SPELL_AURA_MOD_INCREASE_HEALTH_PERCENT2` (`SpellAuraDefines.h:240`).
pub const SPELL_AURA_MOD_INCREASE_HEALTH_PERCENT2: i32 = 145;
/// C++ `AuraType::SPELL_AURA_DEFLECT_SPELLS` (`SpellAuraDefines.h:382`).
pub const SPELL_AURA_DEFLECT_SPELLS: i32 = 287;
/// C++ `AuraType::SPELL_AURA_OPEN_STABLE` (`SpellAuraDefines.h:387`).
pub const SPELL_AURA_OPEN_STABLE: i32 = 292;
/// C++ `AuraType::SPELL_AURA_MOD_FAKE_INEBRIATE` (`SpellAuraDefines.h:399`).
pub const SPELL_AURA_MOD_FAKE_INEBRIATE: i32 = 304;
/// C++ `AuraType::SPELL_AURA_MASTERY` (`SpellAuraDefines.h:413`).
pub const SPELL_AURA_MASTERY: i32 = 318;
/// C++ `AuraType::SPELL_AURA_CHARGE_RECOVERY_AFFECTED_BY_HASTE` (`SpellAuraDefines.h:551`).
pub const SPELL_AURA_CHARGE_RECOVERY_AFFECTED_BY_HASTE: i32 = 456;
/// C++ `AuraType::SPELL_AURA_TRACK_STEALTHED` (`SpellAuraDefines.h:246`).
pub const SPELL_AURA_TRACK_STEALTHED: i32 = 151;
/// C++ `AuraType::SPELL_AURA_ALLOW_TALENT_SWAPPING` (`SpellAuraDefines.h:253`).
pub const SPELL_AURA_ALLOW_TALENT_SWAPPING: i32 = 158;
/// C++ `AuraType::SPELL_AURA_FORCE_BREATH_BAR` (`SpellAuraDefines.h:259`).
pub const SPELL_AURA_FORCE_BREATH_BAR: i32 = 164;
/// C++ `AuraType::SPELL_AURA_SPIRIT_OF_REDEMPTION` (`SpellAuraDefines.h:271`).
pub const SPELL_AURA_SPIRIT_OF_REDEMPTION: i32 = 176;
/// C++ `AuraType::SPELL_AURA_FORCE_MOVE_FORWARD` (`SpellAuraDefines.h:336`).
pub const SPELL_AURA_FORCE_MOVE_FORWARD: i32 = 241;
/// C++ `AuraType::SPELL_AURA_PHASE_ALWAYS_VISIBLE` (`SpellAuraDefines.h:422`).
pub const SPELL_AURA_PHASE_ALWAYS_VISIBLE: i32 = 327;
/// C++ `AuraType::SPELL_AURA_MOD_HOT_PCT` (`SpellAuraDefines.h:354`).
pub const SPELL_AURA_MOD_HOT_PCT: i32 = 259;
/// C++ `AuraType::SPELL_AURA_MOD_INCREASE_ENERGY` (`SpellAuraDefines.h:130`).
pub const SPELL_AURA_MOD_INCREASE_ENERGY: i32 = 35;
/// C++ `AuraType::SPELL_AURA_MOD_MAX_POWER_PCT` (`SpellAuraDefines.h:273`).
pub const SPELL_AURA_MOD_MAX_POWER_PCT: i32 = 178;
/// C++ `AuraType::SPELL_AURA_MOD_COOLDOWN` (`SpellAuraDefines.h:291`).
pub const SPELL_AURA_MOD_COOLDOWN: i32 = 196;
/// C++ `AuraType::SPELL_AURA_MOD_VEHICLE_SPEED_ALWAYS` (`SpellAuraDefines.h:305`).
pub const SPELL_AURA_MOD_VEHICLE_SPEED_ALWAYS: i32 = 210;
/// C++ `AuraType::SPELL_AURA_MOD_MAX_POWER` (`SpellAuraDefines.h:513`).
pub const SPELL_AURA_MOD_MAX_POWER: i32 = 418;
/// C++ `AuraType::SPELL_AURA_PLAY_SCENE` (`SpellAuraDefines.h:525`).
pub const SPELL_AURA_PLAY_SCENE: i32 = 430;
/// C++ `AuraType::SPELL_AURA_MOD_SPELL_CATEGORY_COOLDOWN` (`SpellAuraDefines.h:436`).
pub const SPELL_AURA_MOD_SPELL_CATEGORY_COOLDOWN: i32 = 341;
/// C++ `AuraType::SPELL_AURA_MOD_CHARM` (`SpellAuraDefines.h:101`).
pub const SPELL_AURA_MOD_CHARM: i32 = 6;
/// C++ `AuraType::SPELL_AURA_MOD_FIXATE` (`SpellAuraDefines.h:223`).
pub const SPELL_AURA_MOD_FIXATE: i32 = 128;
/// C++ `AuraType::SPELL_AURA_MOD_ROOT_DISABLE_GRAVITY` (`SpellAuraDefines.h:392`).
pub const SPELL_AURA_MOD_ROOT_DISABLE_GRAVITY: i32 = 297;
/// C++ `AuraType::SPELL_AURA_MOD_STUN_DISABLE_GRAVITY` (`SpellAuraDefines.h:393`).
pub const SPELL_AURA_MOD_STUN_DISABLE_GRAVITY: i32 = 298;
/// C++ `AuraType::SPELL_AURA_MOD_POSSESS` (`SpellAuraDefines.h:97`).
pub const SPELL_AURA_MOD_POSSESS: i32 = 2;
/// C++ `AuraType::SPELL_AURA_MOD_STALKED` (`SpellAuraDefines.h:163`).
pub const SPELL_AURA_MOD_STALKED: i32 = 68;
/// C++ `AuraType::SPELL_AURA_MOD_TOTAL_THREAT` (`SpellAuraDefines.h:198`).
pub const SPELL_AURA_MOD_TOTAL_THREAT: i32 = 103;
/// C++ `AuraType::SPELL_AURA_AOE_CHARM` (`SpellAuraDefines.h:272`).
pub const SPELL_AURA_AOE_CHARM: i32 = 177;
/// C++ `AuraType::SPELL_AURA_MOD_POSSESS_PET` (`SpellAuraDefines.h:473`).
pub const SPELL_AURA_MOD_POSSESS_PET: i32 = 378;
/// C++ `AuraType::SPELL_AURA_BIND_SIGHT` (`SpellAuraDefines.h:96`).
pub const SPELL_AURA_BIND_SIGHT: i32 = 1;
/// C++ `AuraType::SPELL_AURA_STORE_TELEPORT_RETURN_POINT` (`SpellAuraDefines.h:166`).
pub const SPELL_AURA_STORE_TELEPORT_RETURN_POINT: i32 = 71;
/// C++ `AuraType::SPELL_AURA_EMPATHY` (`SpellAuraDefines.h:216`).
pub const SPELL_AURA_EMPATHY: i32 = 121;
/// C++ `AuraType::SPELL_AURA_COMPREHEND_LANGUAGE` (`SpellAuraDefines.h:339`).
pub const SPELL_AURA_COMPREHEND_LANGUAGE: i32 = 244;
/// C++ `AuraType::SPELL_AURA_NO_REAGENT_USE` (`SpellAuraDefines.h:351`).
pub const SPELL_AURA_NO_REAGENT_USE: i32 = 256;
/// C++ `AuraType::SPELL_AURA_OVERRIDE_PET_SPECS` (`SpellAuraDefines.h:546`).
pub const SPELL_AURA_OVERRIDE_PET_SPECS: i32 = 451;
/// C++ `AuraType::SPELL_AURA_COSMETIC_MOUNTED` (`SpellAuraDefines.h:582`).
pub const SPELL_AURA_COSMETIC_MOUNTED: i32 = 487;
/// C++ `AuraType::SPELL_AURA_MOD_ALTERNATIVE_DEFAULT_LANGUAGE` (`SpellAuraDefines.h:584`).
pub const SPELL_AURA_MOD_ALTERNATIVE_DEFAULT_LANGUAGE: i32 = 489;
/// C++ `AuraType::SPELL_AURA_MOD_HEALING_TAKEN_FROM_CASTER` (`SpellAuraDefines.h:599`).
pub const SPELL_AURA_MOD_HEALING_TAKEN_FROM_CASTER: i32 = 504;
/// C++ `AuraType::SPELL_AURA_MOD_INVISIBILITY_DETECT` (`SpellAuraDefines.h:114`).
pub const SPELL_AURA_MOD_INVISIBILITY_DETECT: i32 = 19;
/// C++ `AuraType::SPELL_AURA_EFFECT_IMMUNITY` (`SpellAuraDefines.h:132`).
pub const SPELL_AURA_EFFECT_IMMUNITY: i32 = 37;
/// C++ `AuraType::SPELL_AURA_STATE_IMMUNITY` (`SpellAuraDefines.h:133`).
pub const SPELL_AURA_STATE_IMMUNITY: i32 = 38;
/// C++ `AuraType::SPELL_AURA_TRACK_CREATURES` (`SpellAuraDefines.h:139`).
pub const SPELL_AURA_TRACK_CREATURES: i32 = 44;
/// C++ `AuraType::SPELL_AURA_MOD_STEALTH_LEVEL` (`SpellAuraDefines.h:249`).
pub const SPELL_AURA_MOD_STEALTH_LEVEL: i32 = 154;
/// C++ `AuraType::SPELL_AURA_MOD_RATING` (`SpellAuraDefines.h:284`).
pub const SPELL_AURA_MOD_RATING: i32 = 189;
/// C++ `AuraType::SPELL_AURA_MOD_COMBAT_RATING_FROM_COMBAT_RATING` (`SpellAuraDefines.h:293`).
pub const SPELL_AURA_MOD_COMBAT_RATING_FROM_COMBAT_RATING: i32 = 198;
/// C++ `AuraType::SPELL_AURA_MOD_FACTION` (`SpellAuraDefines.h:338`).
pub const SPELL_AURA_MOD_FACTION: i32 = 243;
/// C++ `AuraType::SPELL_AURA_MOD_RATING_PCT` (`SpellAuraDefines.h:500`).
pub const SPELL_AURA_MOD_RATING_PCT: i32 = 405;
/// C++ `AuraType::SPELL_AURA_MOD_SKILL` (`SpellAuraDefines.h:125`).
pub const SPELL_AURA_MOD_SKILL: i32 = 30;
/// C++ `AuraType::SPELL_AURA_MOD_SKILL_TALENT` (`SpellAuraDefines.h:193`).
pub const SPELL_AURA_MOD_SKILL_TALENT: i32 = 98;
/// C++ `AuraType::SPELL_AURA_MOD_ARMOR_PCT_FROM_STAT` (`SpellAuraDefines.h:363`).
pub const SPELL_AURA_MOD_ARMOR_PCT_FROM_STAT: i32 = 268;
/// C++ `AuraType::SPELL_AURA_MOUNT_RESTRICTIONS` (`SpellAuraDefines.h:431`).
pub const SPELL_AURA_MOUNT_RESTRICTIONS: i32 = 336;
/// C++ `AuraType::SPELL_AURA_MOD_SKILL_2` (`SpellAuraDefines.h:495`).
pub const SPELL_AURA_MOD_SKILL_2: i32 = 400;
/// C++ `AuraType::SPELL_AURA_MOD_MANA_COST_PCT` (`SpellAuraDefines.h:518`).
pub const SPELL_AURA_MOD_MANA_COST_PCT: i32 = 423;
/// C++ `AuraType::SPELL_AURA_MOD_STAT_BONUS_PCT` (`SpellAuraDefines.h:562`).
pub const SPELL_AURA_MOD_STAT_BONUS_PCT: i32 = 467;
/// C++ `AuraType::SPELL_AURA_MOD_REQUIRED_MOUNT_CAPABILITY_FLAGS` (`SpellAuraDefines.h:636`).
pub const SPELL_AURA_MOD_REQUIRED_MOUNT_CAPABILITY_FLAGS: i32 = 541;
/// C++ `AuraType::SPELL_AURA_DETECT_AMORE` (`SpellAuraDefines.h:265`).
pub const SPELL_AURA_DETECT_AMORE: i32 = 170;
/// C++ `AuraType::SPELL_AURA_LEARN_SPELL` (`SpellAuraDefines.h:290`).
pub const SPELL_AURA_LEARN_SPELL: i32 = 195;
/// C++ `AuraType::SPELL_AURA_MOD_OVERRIDE_POWER_DISPLAY` (`SpellAuraDefines.h:497`).
pub const SPELL_AURA_MOD_OVERRIDE_POWER_DISPLAY: i32 = 402;
/// C++ `AuraType::SPELL_AURA_MOD_OVERRIDE_ZONE_PVP_TYPE` (`SpellAuraDefines.h:526`).
pub const SPELL_AURA_MOD_OVERRIDE_ZONE_PVP_TYPE: i32 = 431;
/// C++ `AuraType::SPELL_AURA_TRIGGER_SPELL_ON_EXPIRE` (`SpellAuraDefines.h:590`).
pub const SPELL_AURA_TRIGGER_SPELL_ON_EXPIRE: i32 = 495;
/// C++ `AuraType::SPELL_AURA_CHANNEL_DEATH_ITEM` (`SpellAuraDefines.h:181`).
pub const SPELL_AURA_CHANNEL_DEATH_ITEM: i32 = 86;
/// C++ `AuraType::SPELL_AURA_PHASE` (`SpellAuraDefines.h:356`).
pub const SPELL_AURA_PHASE: i32 = 261;
/// C++ `AuraType::SPELL_AURA_LINKED` (`SpellAuraDefines.h:379`).
pub const SPELL_AURA_LINKED: i32 = 284;
/// C++ `AuraType::SPELL_AURA_LINKED_2` (`SpellAuraDefines.h:380`).
pub const SPELL_AURA_LINKED_2: i32 = 285;
/// C++ `AuraType::SPELL_AURA_OVERRIDE_SPELLS` (`SpellAuraDefines.h:388`).
pub const SPELL_AURA_OVERRIDE_SPELLS: i32 = 293;
/// C++ `AuraType::SPELL_AURA_SET_VEHICLE_ID` (`SpellAuraDefines.h:391`).
pub const SPELL_AURA_SET_VEHICLE_ID: i32 = 296;
/// C++ `AuraType::SPELL_AURA_PHASE_GROUP` (`SpellAuraDefines.h:421`).
pub const SPELL_AURA_PHASE_GROUP: i32 = 326;
/// C++ `AuraType::SPELL_AURA_TRIGGER_SPELL_ON_POWER_PCT` (`SpellAuraDefines.h:423`).
pub const SPELL_AURA_TRIGGER_SPELL_ON_POWER_PCT: i32 = 328;
/// C++ `AuraType::SPELL_AURA_MOD_POWER_GAIN_PCT` (`SpellAuraDefines.h:424`, `Unit::ModifyPower`).
pub const SPELL_AURA_MOD_POWER_GAIN_PCT: i32 = 329;
/// C++ `AuraType::SPELL_AURA_MOD_CRITICAL_DAMAGE_TAKEN_FROM_CASTER` (`SpellAuraDefines.h:596`).
pub const SPELL_AURA_MOD_CRITICAL_DAMAGE_TAKEN_FROM_CASTER: i32 = 501;
/// C++ `AuraType::SPELL_AURA_MOD_ATTACKER_SPELL_HIT_CHANCE` (`SpellAuraDefines.h:281`).
pub const SPELL_AURA_MOD_ATTACKER_SPELL_HIT_CHANCE: i32 = 186;
/// C++ `AuraType::SPELL_AURA_MOD_CRIT_CHANCE_FOR_CASTER_WITH_ABILITIES` (`SpellAuraDefines.h:403`).
pub const SPELL_AURA_MOD_CRIT_CHANCE_FOR_CASTER_WITH_ABILITIES: i32 = 308;
/// C++ `AuraType::SPELL_AURA_ENABLE_ALT_POWER` (`SpellAuraDefines.h:441`).
pub const SPELL_AURA_ENABLE_ALT_POWER: i32 = 346;
/// C++ `AuraType::SPELL_AURA_MOD_SPELL_COOLDOWN_BY_HASTE` (`SpellAuraDefines.h:442`).
pub const SPELL_AURA_MOD_SPELL_COOLDOWN_BY_HASTE: i32 = 347;
/// C++ `AuraType::SPELL_AURA_SHOW_CONFIRMATION_PROMPT` (`SpellAuraDefines.h:489`).
pub const SPELL_AURA_SHOW_CONFIRMATION_PROMPT: i32 = 394;
/// C++ `AuraType::SPELL_AURA_AREA_TRIGGER` (`SpellAuraDefines.h:490`).
pub const SPELL_AURA_AREA_TRIGGER: i32 = 395;
/// C++ `AuraType::SPELL_AURA_TRIGGER_SPELL_ON_POWER_AMOUNT` (`SpellAuraDefines.h:491`).
pub const SPELL_AURA_TRIGGER_SPELL_ON_POWER_AMOUNT: i32 = 396;
/// C++ `AuraType::SPELL_AURA_BATTLEGROUND_PLAYER_POSITION_FACTIONAL` (`SpellAuraDefines.h:492`).
pub const SPELL_AURA_BATTLEGROUND_PLAYER_POSITION_FACTIONAL: i32 = 397;
/// C++ `AuraType::SPELL_AURA_BATTLEGROUND_PLAYER_POSITION` (`SpellAuraDefines.h:493`).
pub const SPELL_AURA_BATTLEGROUND_PLAYER_POSITION: i32 = 398;
/// C++ `AuraType::SPELL_AURA_MOD_COOLDOWN_BY_HASTE_REGEN` (`SpellAuraDefines.h:511`).
pub const SPELL_AURA_MOD_COOLDOWN_BY_HASTE_REGEN: i32 = 416;
/// C++ `AuraType::SPELL_AURA_LINKED_SUMMON` (`SpellAuraDefines.h:523`).
pub const SPELL_AURA_LINKED_SUMMON: i32 = 428;
/// C++ `AuraType::SPELL_AURA_TRIGGER_SPELL_ON_HEALTH_PCT` (`SpellAuraDefines.h:563`).
pub const SPELL_AURA_TRIGGER_SPELL_ON_HEALTH_PCT: i32 = 468;
/// C++ `AuraType::SPELL_AURA_MOD_IGNORE_SHAPESHIFT` (`SpellAuraDefines.h:370`).
pub const SPELL_AURA_MOD_IGNORE_SHAPESHIFT: i32 = 275;
/// C++ `AuraType::SPELL_AURA_MECHANIC_DURATION_MOD` (`SpellAuraDefines.h:327`).
pub const SPELL_AURA_MECHANIC_DURATION_MOD: i32 = 232;
/// C++ `AuraType::SPELL_AURA_MECHANIC_DURATION_MOD_NOT_STACK` (`SpellAuraDefines.h:329`).
pub const SPELL_AURA_MECHANIC_DURATION_MOD_NOT_STACK: i32 = 234;
/// C++ `AuraType::SPELL_AURA_MOD_AURA_DURATION_BY_DISPEL` (`SpellAuraDefines.h:340`).
pub const SPELL_AURA_MOD_AURA_DURATION_BY_DISPEL: i32 = 245;
/// C++ `AuraType::SPELL_AURA_MOD_AURA_DURATION_BY_DISPEL_NOT_STACK` (`SpellAuraDefines.h:341`).
pub const SPELL_AURA_MOD_AURA_DURATION_BY_DISPEL_NOT_STACK: i32 = 246;
/// C++ `AuraType::SPELL_AURA_SHOW_CONFIRMATION_PROMPT_WITH_DIFFICULTY` (`SpellAuraDefines.h:564`).
pub const SPELL_AURA_SHOW_CONFIRMATION_PROMPT_WITH_DIFFICULTY: i32 = 469;
/// C++ `AuraType::SPELL_AURA_OVERRIDE_ACTIONBAR_SPELLS` (`SpellAuraDefines.h:427`).
pub const SPELL_AURA_OVERRIDE_ACTIONBAR_SPELLS: i32 = 332;
/// C++ `AuraType::SPELL_AURA_OVERRIDE_ACTIONBAR_SPELLS_TRIGGERED` (`SpellAuraDefines.h:428`).
pub const SPELL_AURA_OVERRIDE_ACTIONBAR_SPELLS_TRIGGERED: i32 = 333;
