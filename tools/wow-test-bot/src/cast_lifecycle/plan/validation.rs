// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Strict schema validation and supported opcode guards for cast-lifecycle plans.

use super::*;

pub(in crate::cast_lifecycle) fn validate_plan(plan: &Plan) -> Result<()> {
    if plan.timeout_ms == 0 || plan.timeout_ms > MAX_PLAN_TIMEOUT_MS {
        bail!(
            "cast lifecycle timeout_ms must be in 1..={MAX_PLAN_TIMEOUT_MS}, got {}",
            plan.timeout_ms
        );
    }
    if plan.actions.len() > MAX_ACTIONS {
        bail!(
            "cast lifecycle action count {} exceeds the bounded maximum {MAX_ACTIONS}",
            plan.actions.len()
        );
    }
    if plan.expect.len() > MAX_EXPECTATIONS {
        bail!(
            "cast lifecycle expectation count {} exceeds the bounded maximum {MAX_EXPECTATIONS}",
            plan.expect.len()
        );
    }
    if plan
        .character_guid
        .is_some_and(|counter| counter == 0 || counter > OBJECT_GUID_COUNTER_MASK)
    {
        bail!(
            "character_guid override must be a nonzero 40-bit counter (1..={OBJECT_GUID_COUNTER_MASK})"
        );
    }
    // An explicit collection-only observer is useful for later paired analysis;
    // its empty expectation set can never pass the evaluator.
    if plan.observe_only && (!plan.actions.is_empty() || !plan.expect.is_empty()) {
        bail!(
            "observe_only requires empty actions and expectations; pair its facts with the caster capture externally"
        );
    }
    if plan.expect.is_empty() && !plan.observe_only {
        bail!("cast lifecycle plan requires at least one explicit expect rule");
    }
    let mut client_ids = std::collections::HashSet::new();
    for action in &plan.actions {
        match action {
            Action::Cast {
                spell_id,
                cast_id,
                target,
            } => {
                if *spell_id <= 0 || cast_id.empty() {
                    bail!("cast action requires a positive spell_id and non-empty cast_id");
                }
                if !client_ids.insert(*cast_id) {
                    bail!(
                        "cast actions require distinct client CastIDs for unambiguous correlation"
                    );
                }
                if target.is_some_and(|guid| guid.empty()) {
                    bail!("cast action target must be non-empty when provided");
                }
            }
            Action::Cancel {
                cast_id, spell_id, ..
            } => {
                if *spell_id == 0 || cast_id.empty() {
                    bail!("cancel action requires a positive spell_id and non-empty cast_id");
                }
            }
            Action::Wait { milliseconds } if *milliseconds > MAX_WAIT_MS => {
                bail!("wait milliseconds exceeds bounded maximum {MAX_WAIT_MS}");
            }
            Action::WaitForPacket {
                opcode, timeout_ms, ..
            } => {
                if *timeout_ms == 0 || *timeout_ms > MAX_WAIT_MS {
                    bail!(
                        "wait_for_packet timeout_ms must be in 1..={MAX_WAIT_MS}, got {timeout_ms}"
                    );
                }
                if !supported_wait_packet_opcode(*opcode) {
                    bail!(
                        "wait_for_packet opcode 0x{opcode:04X} is unsupported or reserved for authentication/control traffic"
                    );
                }
            }
            Action::ClaimLootRecoveryMoney { expected_coins }
                if !matches!(*expected_coins, 0 | crate::loot_race::RACE_GAMEOBJECT_MONEY) =>
            {
                bail!(
                    "recovery chest expected_coins must be 0 or {}, got {expected_coins}",
                    crate::loot_race::RACE_GAMEOBJECT_MONEY
                );
            }
            Action::WaitForServerDisconnect { timeout_ms }
                if *timeout_ms == 0 || *timeout_ms > MAX_WAIT_MS =>
            {
                bail!(
                    "wait_for_server_disconnect timeout_ms must be in 1..={MAX_WAIT_MS}, got {timeout_ms}"
                );
            }
            Action::SelfRes { spell_id } if *spell_id <= 0 => {
                bail!("self_res action requires a positive int32 spell_id");
            }
            Action::SpiritHealerActivate { healer } => {
                validate_creature_target(healer, "spirit_healer_activate.healer")?;
            }
            Action::AttackSwing { target } => {
                validate_creature_target(target, "attack_swing.target")?;
            }
            Action::AttackStop => {}
            Action::PartyInvite { name, target } => {
                if name.len() > 0x1FF {
                    bail!("party invite name is too long");
                }
                if target.empty() {
                    bail!("party invite target must be non-empty");
                }
            }
            Action::Movement {
                kind,
                x,
                y,
                z,
                orientation,
                fall,
                ..
            } => {
                if ![x, y, z, orientation]
                    .into_iter()
                    .all(|value| value.is_finite())
                {
                    bail!("movement action coordinates and orientation must be finite");
                }
                if *kind == MovementKind::FallLand && fall.is_none() {
                    bail!("fall_land requires finite fall data");
                }
                if let Some(fall) = fall {
                    if fall.fall_time_ms == 0
                        || fall.fall_time_ms > MAX_WAIT_MS as u32
                        || ![fall.z_speed, fall.sin_angle, fall.cos_angle, fall.xy_speed]
                            .into_iter()
                            .all(f32::is_finite)
                    {
                        bail!(
                            "movement fall data requires a bounded positive time and finite floats"
                        );
                    }
                }
            }
            Action::Wait { .. }
            | Action::ReleaseSpirit { .. }
            | Action::ReclaimCorpse { .. }
            | Action::ResurrectResponse { .. }
            | Action::SelfRes { .. }
            | Action::LogoutRequest { .. }
            | Action::LogoutCancel {}
            | Action::ResetInstances {}
            | Action::InstanceLockResponse { .. }
            | Action::RequestRaidInfo {}
            | Action::QueryPlayerNames { .. }
            | Action::SetDifficultyId { .. }
            | Action::SetDungeonDifficulty { .. }
            | Action::PartyInviteResponse { .. }
            | Action::LeaveGroup {}
            | Action::OpenLootRecoveryChest {}
            | Action::ClaimLootRecoveryMoney { .. }
            | Action::ReleaseLootRecoveryChest {}
            | Action::WaitForServerDisconnect { .. } => {}
        }
    }
    for rule in &plan.expect {
        if let ExpectedRule::Packet {
            opcode, body_hex, ..
        } = rule
        {
            if !supported_exact_packet_opcode(*opcode) {
                bail!(
                    "packet expect opcode 0x{opcode:04X} is unsupported or reserved for authentication/control traffic"
                );
            }
            validate_packet_body_hex(body_hex)?;
            continue;
        }
        match rule {
            ExpectedRule::LootResponse { item_entry, .. } if *item_entry == 0 => {
                bail!("loot_response expect rule requires a positive item_entry");
            }
            ExpectedRule::Prepare { client_cast_id, .. } if (*client_cast_id).empty() => {
                bail!("prepare expect rule requires a non-empty client_cast_id");
            }
            ExpectedRule::Start {
                client_cast_id,
                server_cast_id,
                ..
            }
            | ExpectedRule::Go {
                client_cast_id,
                server_cast_id,
                ..
            }
            | ExpectedRule::CastFailed {
                client_cast_id,
                server_cast_id,
                ..
            }
            | ExpectedRule::SpellFailure {
                client_cast_id,
                server_cast_id,
                ..
            }
            | ExpectedRule::SpellFailedOther {
                client_cast_id,
                server_cast_id,
                ..
            } if (*client_cast_id).is_none_or(|guid| guid.empty())
                && (*server_cast_id).is_none_or(|guid| guid.empty()) =>
            {
                bail!("expect rule requires client_cast_id or server_cast_id");
            }
            _ => {}
        }
        match rule {
            ExpectedRule::Start { spell_id, .. }
            | ExpectedRule::Go { spell_id, .. }
            | ExpectedRule::CastFailed { spell_id, .. }
            | ExpectedRule::SpellFailure { spell_id, .. }
            | ExpectedRule::SpellFailedOther { spell_id, .. }
                if *spell_id <= 0 =>
            {
                bail!("expect rule requires a positive spell_id");
            }
            _ => {}
        }
    }
    validate_loot_recovery_plan(plan)?;
    Ok(())
}

fn validate_loot_recovery_plan(plan: &Plan) -> Result<()> {
    let has_recovery_action = plan.actions.iter().any(|action| {
        matches!(
            action,
            Action::OpenLootRecoveryChest {}
                | Action::ClaimLootRecoveryMoney { .. }
                | Action::ReleaseLootRecoveryChest {}
                | Action::WaitForServerDisconnect { .. }
        )
    });
    let has_recovery_rule = plan.expect.iter().any(|rule| {
        matches!(
            rule,
            ExpectedRule::LootResponse { .. }
                | ExpectedRule::LootMoneyNotify { .. }
                | ExpectedRule::LootCoinRemoved {}
                | ExpectedRule::LootRelease {}
        )
    });
    if !has_recovery_action && !has_recovery_rule {
        return Ok(());
    }
    if !has_recovery_action || !has_recovery_rule {
        bail!(
            "recovery chest plans require both the complete typed action sequence and matching loot expectations"
        );
    }
    if plan.finish_policy != FinishPolicy::Disconnect {
        bail!("recovery chest plans require finish_policy=disconnect");
    }
    if plan.actions.len() != 3 {
        bail!("recovery chest plans require exactly three ordered actions");
    }
    if !matches!(&plan.actions[0], Action::OpenLootRecoveryChest {}) {
        bail!("recovery chest plan must open the chest first");
    }
    let Action::ClaimLootRecoveryMoney { expected_coins } = &plan.actions[1] else {
        bail!("recovery chest plan must claim money second");
    };
    let expected_coins = *expected_coins;
    let pre_restart = expected_coins == crate::loot_race::RACE_GAMEOBJECT_MONEY;
    match (&plan.actions[2], pre_restart) {
        (Action::WaitForServerDisconnect { .. }, true) => {}
        (Action::ReleaseLootRecoveryChest {}, false) => {}
        _ => bail!(
            "10-coin plans must hold for server disconnect; zero-coin plans must release the chest"
        ),
    }
    let expected_rules_match = match plan.expect.as_slice() {
        [
            ExpectedRule::LootResponse { coins, item_entry },
            ExpectedRule::LootCoinRemoved {},
            ExpectedRule::LootMoneyNotify { money, money_mod },
        ] if pre_restart => {
            *coins == expected_coins
                && *item_entry == crate::loot_race::DEFAULT_ITEM_ENTRY
                && *money == u64::from(expected_coins)
                && *money_mod == 0
        }
        [
            ExpectedRule::LootResponse { coins, item_entry },
            ExpectedRule::LootCoinRemoved {},
            ExpectedRule::LootMoneyNotify { money, money_mod },
            ExpectedRule::LootRelease {},
        ] if !pre_restart => {
            *coins == expected_coins
                && *item_entry == crate::loot_race::DEFAULT_ITEM_ENTRY
                && *money == u64::from(expected_coins)
                && *money_mod == 0
        }
        _ => false,
    };
    if !expected_rules_match {
        bail!(
            "recovery chest expectations must be ordered LootResponse, CoinRemoved, LootMoneyNotify, plus LootRelease only after the zero-coin retry, with exact fixture values"
        );
    }
    Ok(())
}

fn validate_creature_target(target: &CreatureTarget, field: &str) -> Result<()> {
    let CreatureTarget::Observed(selector) = target else {
        // Literal GUIDs intentionally retain their full negative-test range.
        return Ok(());
    };
    selector
        .validate()
        .with_context(|| format!("invalid {field} observed-creature selector"))
}

fn validate_packet_body_hex(body_hex: &str) -> Result<()> {
    if body_hex.len() % 2 != 0 {
        bail!("packet expect body_hex must contain complete bytes");
    }
    let byte_count = body_hex.len() / 2;
    if byte_count > MAX_EXPECTED_PACKET_BODY_BYTES {
        bail!(
            "packet expect body_hex is {byte_count} bytes; maximum is {MAX_EXPECTED_PACKET_BODY_BYTES}"
        );
    }
    if !body_hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        bail!("packet expect body_hex must contain only hexadecimal digits");
    }
    hex::decode(body_hex).context("decode packet expect body_hex")?;
    Ok(())
}

pub(in crate::cast_lifecycle) fn supported_exact_packet_opcode(opcode: u16) -> bool {
    matches!(
        opcode,
        RAW_SMSG_AREA_SPIRIT_HEALER_TIME
            | RAW_SMSG_ATTACKER_STATE_UPDATE
            | RAW_SMSG_ATTACK_START
            | RAW_SMSG_ATTACK_STOP
            | RAW_SMSG_ATTACK_SWING_ERROR
            | RAW_SMSG_AURA_UPDATE
            | SMSG_CAST_FAILED
            | RAW_SMSG_CORPSE_LOCATION
            | RAW_SMSG_CORPSE_RECLAIM_DELAY
            | RAW_SMSG_DEATH_RELEASE_LOC
            | RAW_SMSG_DURABILITY_DAMAGE_DEATH
            | RAW_SMSG_FORCED_DEATH_UPDATE
            | SMSG_LOGOUT_CANCEL_ACK
            | SMSG_LOGOUT_COMPLETE
            | SMSG_LOGOUT_RESPONSE
            | RAW_SMSG_PRE_RESSURECT
            | RAW_SMSG_REATTACH_RESURRECT
            | RAW_SMSG_RESURRECT_REQUEST
            | SMSG_SPELL_FAILED_OTHER
            | SMSG_SPELL_FAILURE
            | SMSG_SPELL_GO
            | SMSG_SPELL_PREPARE
            | SMSG_SPELL_START
            | RAW_SMSG_UPDATE_OBJECT
            | SMSG_INSTANCE_RESET
            | SMSG_PENDING_RAID_LOCK
            | SMSG_INSTANCE_SAVE_CREATED
            | SMSG_CALENDAR_RAID_LOCKOUT_ADDED
            | SMSG_INSTANCE_INFO
            | SMSG_QUERY_PLAYER_NAMES_RESPONSE
            | SMSG_LOGIN_VERIFY_WORLD
            | SMSG_INSTANCE_RESET_FAILED
            | SMSG_RESET_FAILED_NOTIFY
            | SMSG_SET_DUNGEON_DIFFICULTY
            | SMSG_PARTY_INVITE
            | SMSG_PARTY_UPDATE
            | crate::loot_race::SMSG_PARTY_COMMAND_RESULT
            | crate::loot_race::SMSG_LOOT_RESPONSE
            | crate::loot_race::SMSG_LOOT_MONEY_NOTIFY
            | crate::loot_race::SMSG_COIN_REMOVED
            | SMSG_LOOT_RELEASE
    )
}

pub(in crate::cast_lifecycle) fn supported_wait_packet_opcode(opcode: u16) -> bool {
    supported_exact_packet_opcode(opcode)
        || matches!(
            opcode,
            SMSG_LOGIN_VERIFY_WORLD
                | SMSG_MOVE_ROOT
                | SMSG_MOVE_UNROOT
                | SMSG_MOVE_SET_LAND_WALK
                | SMSG_MOVE_SET_RUN_SPEED
                | SMSG_MOVE_SET_SWIM_SPEED
                | SMSG_MOVE_SET_WATER_WALK
                | SMSG_MOVE_TELEPORT
                | SMSG_NEW_WORLD
                | SMSG_RESUME_TOKEN
                | SMSG_SUSPEND_TOKEN
                | SMSG_TRANSFER_PENDING
        )
}
