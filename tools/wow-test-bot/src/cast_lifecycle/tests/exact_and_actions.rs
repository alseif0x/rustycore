// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

use super::*;

/// Only the pre-preparation CastFailed echoes the client CastID, and only for an
/// ID this plan actually requested; no other failure may seed the mapping.
#[test]
fn cast_failed_identity_is_never_inferred_from_an_unplanned_id() {
    let evidence = Evidence {
        actions: vec![Action::Cast {
            spell_id: 133,
            cast_id: guid(41),
            target: None,
        }],
        ..Evidence::default()
    };
    let mut planned = decode_event(
        0,
        Connection::Instance,
        SMSG_CAST_FAILED,
        &failed_body(guid(41)),
    );
    correlate_event(&evidence, &mut planned);
    assert_eq!(planned.client_cast_id, Some(guid(41)));

    let mut unplanned = decode_event(
        1,
        Connection::Instance,
        SMSG_CAST_FAILED,
        &failed_body(guid(77)),
    );
    correlate_event(&evidence, &mut unplanned);
    assert_eq!(
        unplanned.client_cast_id, None,
        "an arbitrary failure cannot invent a client mapping"
    );

    let mut failure = decode_event(
        2,
        Connection::Instance,
        SMSG_SPELL_FAILURE,
        &spell_failure_body(guid(41), 40),
    );
    correlate_event(&evidence, &mut failure);
    assert_eq!(
        failure.client_cast_id, None,
        "SpellFailure carries the server CastID; only SpellPrepare binds it"
    );

    let prepared = Evidence {
        events: vec![decode_event(
            0,
            Connection::Instance,
            SMSG_SPELL_PREPARE,
            &prepare_body(guid(41), guid(42)),
        )],
        ..Evidence::default()
    };
    let mut bound = decode_event(
        1,
        Connection::Instance,
        SMSG_SPELL_FAILURE,
        &spell_failure_body(guid(42), 40),
    );
    correlate_event(&prepared, &mut bound);
    assert_eq!(bound.client_cast_id, Some(guid(41)));
}

/// Truncated, over-long and structurally wrong payloads are retained as decode
/// errors and can never be accepted.
#[test]
fn decode_failures_are_reported_and_block_acceptance() {
    let truncated = decode_event(
        0,
        Connection::Instance,
        SMSG_SPELL_PREPARE,
        &guid(41).packed(),
    );
    assert!(
        truncated.error.is_some(),
        "a Prepare without the server CastID cannot decode"
    );

    let mut trailing_body = failed_body(guid(41));
    trailing_body.push(0);
    let trailing = decode_event(1, Connection::Instance, SMSG_CAST_FAILED, &trailing_body);
    assert!(
        trailing
            .error
            .as_deref()
            .is_some_and(|error| error.contains("trailing")),
        "{:?}",
        trailing.error
    );

    let server = guid(42);
    let mut padded = spell_cast_body(server, None, false);
    let counts_start = padded.len() - 19;
    write_msb_bits(&mut padded[counts_start..counts_start + 10], 76, 4, 1);
    let padding = decode_event(2, Connection::Instance, SMSG_SPELL_START, &padded);
    assert!(
        padding
            .error
            .as_deref()
            .is_some_and(|error| error.contains("padding is nonzero")),
        "{:?}",
        padding.error
    );

    let mut lying_counts = spell_cast_body(server, None, false);
    let counts_start = lying_counts.len() - 19;
    write_msb_bits(&mut lying_counts[counts_start..counts_start + 10], 0, 16, 1);
    let short = decode_event(3, Connection::Instance, SMSG_SPELL_START, &lying_counts);
    assert!(short.error.is_some(), "a missing hit target cannot decode");

    let mut evidence = Evidence {
        events: vec![
            decode_event(
                0,
                Connection::Instance,
                SMSG_SPELL_START,
                &spell_cast_body(server, None, false),
            ),
            trailing,
        ],
        expected_rules: vec![expected(start_rule(server))],
        logout_confirmed: true,
        ..Evidence::default()
    };
    evaluate(&mut evidence);
    assert!(evidence.expected_rules[0].matched);
    assert!(!evidence.passed);
    assert!(
        evidence
            .failure
            .as_deref()
            .unwrap()
            .contains("cannot accept undecoded event"),
        "{:?}",
        evidence.failure
    );
}

/// Every optional SpellCastData section in C++ order, including the reflect
/// miss status, rune block, ammo fields and the full combat log tail.
#[test]
fn optional_cast_sections_decode_runes_ammo_miss_status_and_full_log() {
    let server = guid(42);
    let mut body = Vec::new();
    body.extend(guid(9).packed()); // CasterGUID
    body.extend(guid(9).packed()); // CasterUnit
    body.extend(server.packed()); // CastID
    body.extend(guid(7).packed()); // OriginalCastID
    body.extend(133i32.to_le_bytes()); // SpellID
    body.extend(77u32.to_le_bytes()); // Visual
    body.extend(0x2u32.to_le_bytes()); // CastFlags
    body.extend(0u32.to_le_bytes()); // CastFlagsEx
    body.extend(1500u32.to_le_bytes()); // CastTime
    body.extend(0u32.to_le_bytes()); // MissileTrajectory.TravelTime
    body.extend(0f32.to_le_bytes()); // MissileTrajectory.Pitch
    body.push(0); // DestLocSpellCastIndex
    body.extend(0u32.to_le_bytes()); // Immunities.School
    body.extend(0u32.to_le_bytes()); // Immunities.Value
    body.extend(0u32.to_le_bytes()); // Predict.Points
    body.push(0); // Predict.Type
    body.extend(Guid { low: 0, high: 0 }.packed()); // Predict.BeaconGUID
    let mut counts = [0u8; 10];
    write_msb_bits(&mut counts, 0, 16, 1); // HitTargets
    write_msb_bits(&mut counts, 16, 16, 1); // MissTargets
    write_msb_bits(&mut counts, 32, 16, 1); // MissStatus
    write_msb_bits(&mut counts, 48, 9, 1); // RemainingPower
    write_msb_bits(&mut counts, 57, 1, 1); // RemainingRunes present
    write_msb_bits(&mut counts, 74, 1, 1); // AmmoDisplayID present
    write_msb_bits(&mut counts, 75, 1, 1); // AmmoInventoryType present
    body.extend(counts);
    let mut header = [0u8; 5];
    write_msb_bits(&mut header, 0, 28, 0x2); // TARGET_FLAG_UNIT
    body.extend(header);
    body.extend(guid(22).packed()); // Target.Unit
    body.extend(Guid { low: 0, high: 0 }.packed()); // Target.Item
    body.extend(guid(22).packed()); // HitTargets[0]
    body.extend(guid(23).packed()); // MissTargets[0]
    body.push(11); // MissStatus[0].Reason == SPELL_MISS_REFLECT
    body.push(2); // MissStatus[0].ReflectStatus
    body.extend((-50i32).to_le_bytes()); // RemainingPower[0].Cost
    body.push(4); // RemainingPower[0].Type
    body.push(1); // RuneData.Start
    body.push(2); // RuneData.Count
    body.extend(2u32.to_le_bytes()); // RuneData.Cooldowns size
    body.extend([9u8, 8]);
    body.extend(1234i32.to_le_bytes()); // AmmoDisplayID
    body.extend(5i32.to_le_bytes()); // AmmoInventoryType
    body.push(1); // FullCombatLog bit
    body.extend(1000i64.to_le_bytes()); // Health
    body.extend(11i32.to_le_bytes()); // AttackPower
    body.extend(12i32.to_le_bytes()); // SpellPower
    body.extend(13i32.to_le_bytes()); // Armor
    let mut log_counts = [0u8; 2];
    write_msb_bits(&mut log_counts, 0, 9, 1);
    body.extend(log_counts);
    body.extend(0i32.to_le_bytes()); // PowerData[0].PowerType
    body.extend(90i32.to_le_bytes()); // PowerData[0].Amount
    body.extend(50i32.to_le_bytes()); // PowerData[0].Cost

    let event = decode_event(0, Connection::Instance, SMSG_SPELL_GO, &body);
    assert_eq!(event.error, None, "{:?}", event.error);
    assert_eq!(event.original_cast_id, Some(guid(7)));
    assert_eq!(event.cast_time_ms, Some(1500));
    assert_eq!(event.hit_targets, vec![guid(22)]);
    assert_eq!(event.miss_targets, vec![guid(23)]);
    assert_eq!(event.miss_statuses.len(), 1);
    assert_eq!(event.miss_statuses[0].reason, 11);
    assert_eq!(event.miss_statuses[0].reflect_status, Some(2));
    assert_eq!(
        event.remaining_power,
        vec![PowerFact {
            amount: -50,
            power_type: 4
        }]
    );
    let runes = event.remaining_runes.as_ref().expect("rune block");
    assert_eq!(
        (runes.start, runes.count, runes.cooldowns.as_slice()),
        (1, 2, &[9u8, 8][..])
    );
    assert_eq!(event.ammo_display_id, Some(1234));
    assert_eq!(event.ammo_inventory_type, Some(5));
    assert_eq!(event.full_combat_log, Some(true));
    assert_eq!(event.full_log_power_count, Some(1));
    assert_eq!(
        event
            .target
            .as_ref()
            .map(|target| (target.flags, target.unit)),
        Some((0x2, guid(22)))
    );

    // The same bytes must not satisfy an "empty target" or hit/miss expectation.
    let mut evidence = Evidence {
        events: vec![event],
        expected_rules: vec![expected(ExpectedRule::Go {
            metadata: None,
            client_cast_id: None,
            server_cast_id: Some(server),
            spell_id: 133,
            target: TargetExpectation::Empty,
            cast_flags: Some(2),
            cast_flags_ex: Some(0),
            hit_targets: Some(1),
            miss_targets: Some(1),
            full_combat_log: Some(true),
        })],
        logout_confirmed: true,
        ..Evidence::default()
    };
    evaluate(&mut evidence);
    assert!(!evidence.passed, "a unit target cannot match `empty`");
}

/// The bot exit code and final-state report never treat an unproven or
/// observation-only cast evidence block as a successful run.
#[test]
fn cast_lifecycle_run_result_requires_a_proven_pass() {
    let logged_in = BotRunResult {
        world_auth: true,
        enum_characters: true,
        player_login_verified: true,
        ..BotRunResult::default()
    };
    let mut result = BotRunResult {
        cast_lifecycle: Some(Evidence::default()),
        ..logged_in
    };
    assert!(!result.success(false, false, false));

    // An observer capture whose facts satisfy every rule still evaluates to
    // `passed: false`, so the run can never be reported as successful.
    let server = guid(42);
    let mut observed = Evidence {
        observe_only: true,
        events: vec![decode_event(
            0,
            Connection::Instance,
            SMSG_SPELL_START,
            &spell_cast_body(server, None, false),
        )],
        expected_rules: vec![expected(start_rule(server))],
        logout_confirmed: true,
        ..Evidence::default()
    };
    evaluate(&mut observed);
    assert!(observed.expected_rules[0].matched);
    result.cast_lifecycle = Some(observed);
    assert!(
        !result.success(false, false, false),
        "an observer capture is never a successful run"
    );

    result.cast_lifecycle = Some(Evidence {
        passed: true,
        logout_confirmed: true,
        ..Evidence::default()
    });
    assert!(result.success(false, false, false));

    result.player_login_verified = false;
    assert!(
        !result.success(false, false, false),
        "cast acceptance still requires a verified login"
    );
}

fn exact_packet_fact(connection: Connection, opcode: u16, body: &[u8]) -> ExpectedFact {
    expected(ExpectedRule::Packet {
        connection,
        opcode,
        body_hex: hex::encode(body),
    })
}

#[test]
fn death_action_builders_preserve_target_wire_bytes() {
    assert_eq!(
        build_action_packet(&Action::ReleaseSpirit {
            check_instance: true
        }),
        (CMSG_RELEASE_SPIRIT, vec![0x80])
    );
    assert_eq!(
        build_action_packet(&Action::ReleaseSpirit {
            check_instance: false
        }),
        (CMSG_RELEASE_SPIRIT, vec![0x00])
    );

    let nonempty = guid(0x0102);
    let packed_nonempty = vec![0x03, 0x00, 0x02, 0x01];
    assert_eq!(
        build_action_packet(&Action::ReclaimCorpse { corpse: nonempty }),
        (CMSG_RECLAIM_CORPSE, packed_nonempty.clone())
    );
    assert_eq!(
        build_action_packet(&Action::ReclaimCorpse {
            corpse: Guid { low: 0, high: 0 }
        }),
        (CMSG_RECLAIM_CORPSE, vec![0, 0])
    );
    assert_eq!(
        build_action_packet(&Action::SpiritHealerActivate {
            healer: CreatureTarget::Guid(nonempty)
        }),
        (CMSG_SPIRIT_HEALER_ACTIVATE, packed_nonempty.clone())
    );
    assert_eq!(
        build_action_packet(&Action::SpiritHealerActivate {
            healer: CreatureTarget::Guid(Guid { low: 0, high: 0 })
        }),
        (CMSG_SPIRIT_HEALER_ACTIVATE, vec![0, 0])
    );
    assert_eq!(
        build_action_packet(&Action::ResurrectResponse {
            offerer: nonempty,
            response: 0x0102_0304,
        }),
        (
            CMSG_RESURRECT_RESPONSE,
            vec![0x03, 0x00, 0x02, 0x01, 0x04, 0x03, 0x02, 0x01]
        )
    );
    assert_eq!(
        build_action_packet(&Action::ResurrectResponse {
            offerer: Guid { low: 0, high: 0 },
            response: 2,
        }),
        (CMSG_RESURRECT_RESPONSE, vec![0, 0, 2, 0, 0, 0])
    );
    assert_eq!(
        build_action_packet(&Action::SelfRes { spell_id: 21_169 }),
        (CMSG_SELF_RES, vec![0xB1, 0x52, 0, 0])
    );
    assert_eq!(
        build_action_packet(&Action::AttackSwing {
            target: CreatureTarget::Guid(nonempty)
        }),
        (CMSG_ATTACK_SWING, packed_nonempty.clone())
    );
    assert_eq!(
        build_action_packet(&Action::AttackSwing {
            target: CreatureTarget::Guid(Guid { low: 0, high: 0 })
        }),
        (CMSG_ATTACK_SWING, vec![0, 0])
    );
}

#[test]
fn attack_stop_preserves_native_empty_request_shape() {
    let plan: Plan = serde_json::from_str(
        r#"{"actions":[{"action":"attack_stop"}],"expect":[{"event":"packet","connection":"realm","opcode":9860,"body_hex":""}]}"#,
    )
    .unwrap();
    plan::validate_plan(&plan).unwrap();
    assert!(matches!(plan.actions.as_slice(), [Action::AttackStop]));
    assert_eq!(
        serde_json::to_value(&plan.actions[0]).unwrap(),
        serde_json::json!({"action":"attack_stop"})
    );
    assert_eq!(build_action_packet(&plan.actions[0]), (0x3256, Vec::new()));
}

#[test]
fn logout_actions_preserve_native_wire_shapes_and_strict_plan_fields() {
    let plan: Plan = serde_json::from_str(
        r#"{
            "actions":[
                {"action":"logout_request","idle_logout":false},
                {"action":"logout_request","idle_logout":true},
                {"action":"logout_cancel"}
            ],
            "expect":[
                {"event":"packet","connection":"instance","opcode":9859,"body_hex":"0000000000"},
                {"event":"packet","connection":"instance","opcode":9861,"body_hex":""}
            ]
        }"#,
    )
    .unwrap();
    plan::validate_plan(&plan).unwrap();

    assert_eq!(
        serde_json::to_value(&plan.actions).unwrap(),
        serde_json::json!([
            {"action":"logout_request","idle_logout":false},
            {"action":"logout_request","idle_logout":true},
            {"action":"logout_cancel"}
        ])
    );
    assert_eq!(action_name(&plan.actions[0]), "logout_request");
    assert_eq!(action_name(&plan.actions[2]), "logout_cancel");
    assert_eq!(
        build_action_packet(&plan.actions[0]),
        (CMSG_LOGOUT_REQUEST, vec![0])
    );
    assert_eq!(
        build_action_packet(&plan.actions[1]),
        (CMSG_LOGOUT_REQUEST, vec![1])
    );
    assert_eq!(
        build_action_packet(&plan.actions[2]),
        (CMSG_LOGOUT_CANCEL, Vec::new())
    );
    assert_eq!(CMSG_LOGOUT_REQUEST, 0x34D6);
    assert_eq!(CMSG_LOGOUT_CANCEL, 0x34D8);

    for (label, action) in [
        (
            "logout_request unknown field",
            r#"{"action":"logout_request","idle_logout":false,"unexpected":1}"#,
        ),
        (
            "logout_cancel unknown field",
            r#"{"action":"logout_cancel","unexpected":1}"#,
        ),
        (
            "logout_request missing idle_logout",
            r#"{"action":"logout_request"}"#,
        ),
    ] {
        let json = format!(
            r#"{{"actions":[{action}],"expect":[{{"event":"packet","connection":"instance","opcode":9859,"body_hex":"0000000000"}}]}}"#
        );
        assert!(plan_rejected(&json), "{label} must be rejected");
    }
}

#[test]
fn instance_and_party_action_builders_match_native_shapes_and_strict_fields() {
    let target = Guid {
        low: 0x11,
        high: 0x22,
    };
    let plan: Plan = serde_json::from_str(
        r#"{
            "actions":[
                {"action":"reset_instances"},
                {"action":"set_difficulty_id","difficulty_id":2},
                {"action":"party_invite","name":"Peer","target":{"low":17,"high":34}},
                {"action":"party_invite_response","accept":true},
                {"action":"party_invite_response","accept":false}
            ],
            "expect":[{"event":"packet","connection":"instance","opcode":9859,"body_hex":"0000000000"}]
        }"#,
    )
    .unwrap();
    plan::validate_plan(&plan).unwrap();

    assert_eq!(action_name(&plan.actions[0]), "reset_instances");
    assert_eq!(action_name(&plan.actions[1]), "set_difficulty_id");
    assert_eq!(action_name(&plan.actions[2]), "party_invite");
    assert_eq!(action_name(&plan.actions[3]), "party_invite_response");
    assert_eq!(
        build_action_packet(&plan.actions[0]),
        (CMSG_RESET_INSTANCES, Vec::new())
    );
    assert_eq!(
        build_action_packet(&plan.actions[1]),
        (CMSG_SET_DIFFICULTY_ID, 2u32.to_le_bytes().to_vec())
    );
    assert_eq!(CMSG_RESET_INSTANCES, 0x366A);
    assert_eq!(CMSG_SET_DIFFICULTY_ID, 0x3222);
    assert_eq!(
        build_realm_action_packet(&plan.actions[2]).unwrap(),
        (
            CMSG_PARTY_INVITE,
            crate::loot_race::build_party_invite("Peer", target.low, target.high).unwrap(),
        )
    );
    assert_eq!(
        build_realm_action_packet(&plan.actions[3]).unwrap(),
        (CMSG_PARTY_INVITE_RESPONSE, vec![0x40])
    );
    assert_eq!(
        build_realm_action_packet(&plan.actions[4]).unwrap(),
        (CMSG_PARTY_INVITE_RESPONSE, vec![0x00])
    );
    assert_eq!(CMSG_PARTY_INVITE, 0x3604);
    assert_eq!(CMSG_PARTY_INVITE_RESPONSE, 0x3606);
    let leave = Action::LeaveGroup {};
    assert_eq!(action_name(&leave), "leave_group");
    assert_eq!(
        build_realm_action_packet(&leave).unwrap(),
        (CMSG_LEAVE_GROUP, vec![0])
    );
    assert_eq!(CMSG_LEAVE_GROUP, 0x364C);
    assert!(serde_json::from_str::<Action>(r#"{"action":"leave_group","unexpected":1}"#).is_err());

    for action in [
        r#"{"action":"reset_instances","unexpected":1}"#,
        r#"{"action":"set_difficulty_id","difficulty_id":2,"unexpected":1}"#,
        r#"{"action":"party_invite","name":"Peer","target":{"low":17,"high":34},"unexpected":1}"#,
        r#"{"action":"party_invite_response","accept":true,"unexpected":1}"#,
    ] {
        assert!(serde_json::from_str::<Action>(action).is_err(), "{action}");
    }
}

#[test]
fn set_dungeon_difficulty_action_preserves_instance_wire_shape_and_strict_fields() {
    let action = Action::SetDungeonDifficulty { difficulty_id: 2 };
    assert_eq!(action_name(&action), "set_dungeon_difficulty");
    assert_eq!(
        build_action_packet(&action),
        (CMSG_SET_DUNGEON_DIFFICULTY, 2u32.to_le_bytes().to_vec())
    );
    assert_eq!(CMSG_SET_DUNGEON_DIFFICULTY, 0x3684);

    let plan: Plan = serde_json::from_str(
        r#"{"actions":[{"action":"set_dungeon_difficulty","difficulty_id":2}],"expect":[{"event":"packet","connection":"realm","opcode":9892,"body_hex":"02000000"}]}"#,
    )
    .unwrap();
    plan::validate_plan(&plan).unwrap();
    assert!(matches!(
        plan.actions.as_slice(),
        [Action::SetDungeonDifficulty { difficulty_id: 2 }]
    ));
    assert!(
        serde_json::from_str::<Action>(
            r#"{"action":"set_dungeon_difficulty","difficulty_id":2,"unexpected":1}"#
        )
        .is_err()
    );
}

#[test]
fn death_plan_keeps_server_negative_inputs_and_validates_only_wire_fields() {
    let plan: Plan = serde_json::from_str(
        r#"{
            "actions":[
                {"action":"release_spirit","check_instance":true},
                {"action":"reclaim_corpse","corpse":{"low":0,"high":0}},
                {"action":"spirit_healer_activate","healer":{"low":0,"high":0}},
                {"action":"resurrect_response","offerer":{"low":0,"high":0},"response":4294967295},
                {"action":"self_res","spell_id":21169},
                {"action":"attack_swing","target":{"low":0,"high":0}}
            ],
            "expect":[{"event":"packet","connection":"realm","opcode":9860,"body_hex":""}]
        }"#,
    )
    .unwrap();
    plan::validate_plan(&plan).unwrap();
    assert_eq!(plan.finish_policy, FinishPolicy::Logout);
    assert!(matches!(
        &plan.actions[2],
        Action::SpiritHealerActivate {
            healer: CreatureTarget::Guid(Guid { low: 0, high: 0 })
        }
    ));
    assert_eq!(
        build_action_packet(&plan.actions[2]),
        (CMSG_SPIRIT_HEALER_ACTIVATE, vec![0, 0])
    );
    assert!(matches!(
        &plan.actions[5],
        Action::AttackSwing {
            target: CreatureTarget::Guid(Guid { low: 0, high: 0 })
        }
    ));
    assert_eq!(
        build_action_packet(&plan.actions[5]),
        (CMSG_ATTACK_SWING, vec![0, 0])
    );

    for bad_spell_id in [0, -1] {
        let json = format!(
            r#"{{"actions":[{{"action":"self_res","spell_id":{bad_spell_id}}}],"expect":[{{"event":"packet","connection":"realm","opcode":9860,"body_hex":""}}]}}"#
        );
        assert!(plan_rejected(&json), "self_res spell id {bad_spell_id}");
    }
    let explicit_disconnect: Plan = serde_json::from_str(
        r#"{"finish_policy":"disconnect","actions":[],"expect":[{"event":"packet","connection":"realm","opcode":9860,"body_hex":""}]}"#,
    )
    .unwrap();
    assert_eq!(explicit_disconnect.finish_policy, FinishPolicy::Disconnect);
}

#[test]
fn instance_and_party_packets_are_supported_for_waits_and_exact_expectations() {
    for (opcode, body_hex) in [
        (SMSG_INSTANCE_RESET, "21000000"),
        (SMSG_INSTANCE_RESET_FAILED, "2100000000"),
        (SMSG_RESET_FAILED_NOTIFY, ""),
        (SMSG_SET_DUNGEON_DIFFICULTY, "02000000"),
        (SMSG_PARTY_INVITE, ""),
        (SMSG_PARTY_UPDATE, ""),
    ] {
        assert!(plan::supported_exact_packet_opcode(opcode));
        assert!(plan::supported_wait_packet_opcode(opcode));
        let json = format!(
            r#"{{"actions":[{{"action":"wait_for_packet","connection":"instance","opcode":{opcode},"timeout_ms":100}}],"expect":[{{"event":"packet","connection":"instance","opcode":{opcode},"body_hex":"{body_hex}"}}]}}"#
        );
        let plan: Plan = serde_json::from_str(&json).unwrap();
        plan::validate_plan(&plan).unwrap();
    }

    for opcode in [
        REDACTED_SMSG_AUTH_CHALLENGE,
        REDACTED_SMSG_AUTH_FAILED,
        REDACTED_SMSG_AUTH_RESPONSE,
        REDACTED_SMSG_ENTER_ENCRYPTED_MODE,
        REDACTED_SMSG_CONNECT_TO,
        0xFFFF,
    ] {
        assert!(!plan::supported_exact_packet_opcode(opcode));
        assert!(!plan::supported_wait_packet_opcode(opcode));
    }
}

#[test]
fn exact_packet_plan_hex_is_bounded_and_auth_control_opcodes_are_forbidden() {
    let valid = r#"{"actions":[],"expect":[{"event":"packet","connection":"realm","opcode":9860,"body_hex":""}]}"#;
    let parsed: Plan = serde_json::from_str(valid).unwrap();
    plan::validate_plan(&parsed).unwrap();

    for (label, body_hex, opcode) in [
        ("truncated byte", "abc", 9939),
        ("non-hex body", "zz", 9939),
        ("auth challenge", "", 0x3048),
        ("encrypted mode", "", 0x3049),
        ("connect-to key", "", 0x304D),
        ("unsupported gameplay opcode", "", 0xFFFF),
    ] {
        let json = format!(
            r#"{{"actions":[],"expect":[{{"event":"packet","connection":"realm","opcode":{opcode},"body_hex":"{body_hex}"}}]}}"#
        );
        assert!(
            plan_rejected(&json),
            "{label} must be rejected before login"
        );
    }

    let oversized_hex = "00".repeat(64 * 1024 + 1);
    let oversized_plan = format!(
        r#"{{"actions":[],"expect":[{{"event":"packet","connection":"instance","opcode":9939,"body_hex":"{oversized_hex}"}}]}}"#
    );
    assert!(
        plan_rejected(&oversized_plan),
        "oversized packet bodies are bounded"
    );
}

#[test]
fn exact_packet_expectations_match_per_route_without_cross_route_ordering() {
    let realm_body = [0x80, 0x01];
    let instance_body = [0x02, 0x03];
    let mut evidence = Evidence {
        events: vec![
            decode_event(
                0,
                Connection::Realm,
                RAW_SMSG_DEATH_RELEASE_LOC,
                &realm_body,
            ),
            decode_event(
                1,
                Connection::Instance,
                RAW_SMSG_AURA_UPDATE,
                &instance_body,
            ),
        ],
        expected_rules: vec![
            exact_packet_fact(Connection::Instance, RAW_SMSG_AURA_UPDATE, &instance_body),
            exact_packet_fact(Connection::Realm, RAW_SMSG_DEATH_RELEASE_LOC, &realm_body),
        ],
        ..Evidence::default()
    };
    evaluate(&mut evidence);
    assert!(
        evidence.passed,
        "opposite cross-route arrival is not a gate"
    );
    assert_eq!(
        evidence
            .expected_rules
            .iter()
            .map(|fact| fact.event_sequence)
            .collect::<Vec<_>>(),
        vec![Some(1), Some(0)]
    );
    assert_eq!(evidence.events[0].body_hex, "8001");
}

#[test]
fn exact_packet_expectations_reject_wrong_route_duplicates_and_route_order() {
    let body = [0x10, 0x20];
    let opcode = RAW_SMSG_DEATH_RELEASE_LOC;
    let mut wrong_route = Evidence {
        events: vec![decode_event(0, Connection::Instance, opcode, &body)],
        expected_rules: vec![exact_packet_fact(Connection::Realm, opcode, &body)],
        ..Evidence::default()
    };
    evaluate(&mut wrong_route);
    assert!(!wrong_route.passed);
    assert!(!wrong_route.expected_rules[0].matched);
    assert!(
        wrong_route
            .failure
            .as_deref()
            .unwrap()
            .contains("wrong-route")
    );

    let mut duplicate = Evidence {
        events: vec![
            decode_event(0, Connection::Realm, opcode, &body),
            decode_event(1, Connection::Realm, opcode, &body),
        ],
        expected_rules: vec![exact_packet_fact(Connection::Realm, opcode, &body)],
        ..Evidence::default()
    };
    evaluate(&mut duplicate);
    assert!(!duplicate.passed);
    assert!(duplicate.failure.as_deref().unwrap().contains("duplicate"));

    let first = [0x01];
    let second = [0x02];
    let mut out_of_order = Evidence {
        events: vec![
            decode_event(0, Connection::Realm, opcode, &second),
            decode_event(1, Connection::Realm, opcode, &first),
        ],
        expected_rules: vec![
            exact_packet_fact(Connection::Realm, opcode, &first),
            exact_packet_fact(Connection::Realm, opcode, &second),
        ],
        ..Evidence::default()
    };
    evaluate(&mut out_of_order);
    assert!(out_of_order.expected_rules[0].matched);
    assert!(!out_of_order.expected_rules[1].matched);
    assert!(!out_of_order.passed);
}

#[test]
fn trace_keeps_write_attempt_failure_and_redacts_control_bodies() {
    let mut evidence = Evidence::default();
    record_action_boundary(
        &mut evidence,
        Some(0),
        "release_spirit",
        TraceKind::ActionStarted,
        None,
    );
    let sent = record_send_attempt(
        &mut evidence,
        Connection::Instance,
        Some(0),
        "release_spirit",
        CMSG_RELEASE_SPIRIT,
        &[0x80],
    );
    record_write_failed(&mut evidence, sent, "connection reset during local write");
    record_action_boundary(
        &mut evidence,
        Some(0),
        "release_spirit",
        TraceKind::ActionFailed,
        Some("connection reset during local write".to_string()),
    );
    evidence.failure = Some("action failed: connection reset during local write".to_string());

    let packet = &evidence.sent_packets[0];
    assert!(packet.write_attempted);
    assert!(!packet.write_completed);
    assert_eq!(
        packet.write_error.as_deref(),
        Some("connection reset during local write")
    );
    assert_eq!(packet.body_hex, "80");
    assert_eq!(
        evidence
            .trace
            .iter()
            .map(|entry| entry.kind.clone())
            .collect::<Vec<_>>(),
        vec![
            TraceKind::ActionStarted,
            TraceKind::SendAttempted,
            TraceKind::LocalWriteFailed,
            TraceKind::ActionFailed,
        ]
    );
    assert_eq!(packet.connection_sequence, 0);
    assert_eq!(packet.observation_sequence, 1);
    let failure_report = serde_json::to_string(&evidence).unwrap();
    assert!(failure_report.contains("\"write_attempted\":true"));
    assert!(failure_report.contains("\"write_completed\":false"));
    assert!(failure_report.contains("\"body_hex\":\"80\""));

    let completed = record_send_attempt(
        &mut evidence,
        Connection::Realm,
        Some(1),
        "resurrect_response",
        CMSG_RESURRECT_RESPONSE,
        &[0, 0, 0, 0, 0, 0],
    );
    record_write_completed(&mut evidence, completed);
    assert!(evidence.sent_packets[completed].write_attempted);
    assert!(evidence.sent_packets[completed].write_completed);
    assert_eq!(evidence.sent_packets[completed].write_error, None);
    assert_eq!(evidence.trace[4].kind, TraceKind::SendAttempted);
    assert_eq!(evidence.trace[5].kind, TraceKind::LocalWriteCompleted);

    let mut observed = Evidence::default();
    assert_eq!(
        record_observed_packet(
            &mut observed,
            Connection::Realm,
            RAW_SMSG_DEATH_RELEASE_LOC,
            &[0xA1],
        ),
        Some(0)
    );
    assert_eq!(
        record_observed_packet(
            &mut observed,
            Connection::Realm,
            RAW_SMSG_CORPSE_RECLAIM_DELAY,
            &[0xB2],
        ),
        Some(1)
    );
    assert_eq!(
        record_observed_packet(
            &mut observed,
            Connection::Instance,
            RAW_SMSG_AURA_UPDATE,
            &[0xC3],
        ),
        Some(2)
    );
    assert_eq!(observed.events[0].body_hex, "a1");
    assert_eq!(observed.events[0].connection, Connection::Realm);
    assert_eq!(observed.events[0].connection_sequence, 0);
    assert_eq!(observed.events[0].observation_sequence, 0);
    assert_eq!(observed.events[1].connection_sequence, 1);
    assert_eq!(observed.events[1].observation_sequence, 1);
    assert_eq!(observed.events[2].connection, Connection::Instance);
    assert_eq!(observed.events[2].connection_sequence, 0);
    assert_eq!(observed.events[2].observation_sequence, 2);
    assert_eq!(
        observed.packet_payload_encoding,
        "logical_decrypted_uncompressed"
    );
    assert_eq!(observed.merged_observation_order, "client_poll_arrival");
    assert!(!observed.cross_connection_order_is_server_enqueue);

    let secret_payload = [0xDE, 0xAD, 0xBE, 0xEF];
    let mut privacy = Evidence::default();
    for (index, opcode) in [
        REDACTED_SMSG_AUTH_CHALLENGE,
        REDACTED_SMSG_AUTH_FAILED,
        REDACTED_SMSG_AUTH_RESPONSE,
        REDACTED_SMSG_ENTER_ENCRYPTED_MODE,
        REDACTED_SMSG_CONNECT_TO,
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(
            record_observed_packet(&mut privacy, Connection::Realm, opcode, &secret_payload,),
            None
        );
        assert_eq!(privacy.trace[index].sequence, index);
        assert_eq!(privacy.trace[index].connection_sequence, Some(index));
    }
    assert!(privacy.events.is_empty());
    assert_eq!(privacy.trace.len(), 5);
    assert_eq!(privacy.trace[0].kind, TraceKind::PacketRedacted);
    assert!(privacy.trace[0].body_redacted);
    assert_eq!(privacy.trace[0].connection, Some(Connection::Realm));
    assert_eq!(privacy.trace[0].connection_sequence, Some(0));
    assert!(privacy.trace.iter().all(|entry| entry.opcode.is_some()));
    let report_json = serde_json::to_string(&privacy).unwrap();
    assert!(!report_json.contains("deadbeef"));
    assert!(!report_json.contains(&format!("{:x}", Sha256::digest(secret_payload))));
}

#[test]
fn finish_policies_keep_default_logout_and_disconnect_claims_distinct() {
    assert_eq!(FinishPolicy::default(), FinishPolicy::Logout);
    let body = [0x44];
    let mut disconnected = Evidence {
        finish_policy: FinishPolicy::Disconnect,
        local_disconnect_recorded: true,
        finish_completed: true,
        logout_confirmed: true,
        logout_route: Some("realm".to_string()),
        events: vec![decode_event(
            0,
            Connection::Realm,
            RAW_SMSG_DEATH_RELEASE_LOC,
            &body,
        )],
        expected_rules: vec![exact_packet_fact(
            Connection::Realm,
            RAW_SMSG_DEATH_RELEASE_LOC,
            &body,
        )],
        ..Evidence::default()
    };
    finalize_finish(&mut disconnected);
    assert!(disconnected.passed);
    assert!(disconnected.local_disconnect_recorded);
    assert!(!disconnected.logout_confirmed);
    assert_eq!(disconnected.logout_route, None);
    assert!(disconnected.finish_completed);
}
