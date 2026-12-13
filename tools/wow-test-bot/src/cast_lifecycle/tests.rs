use super::*;

mod exact_and_actions;
mod movement_controls;
mod packet_waits;
mod recovery_chest;

fn expected(rule: ExpectedRule) -> ExpectedFact {
    ExpectedFact {
        rule,
        matched: false,
        event_sequence: None,
        detail: String::new(),
    }
}

fn failed_body(cast: Guid) -> Vec<u8> {
    let mut bytes = cast.packed();
    for value in [133i32, 77, 63, 0, 0] {
        bytes.extend(value.to_le_bytes());
    }
    bytes
}

#[test]
fn failure_correlates_server_id_only_after_prepare() {
    let mut event = decode_event(
        1,
        Connection::Instance,
        SMSG_CAST_FAILED,
        &failed_body(guid(42)),
    );
    assert_eq!(event.client_cast_id, None);
    let mut mapping = guid(41).packed();
    mapping.extend(guid(42).packed());
    let evidence = Evidence {
        events: vec![decode_event(
            0,
            Connection::Instance,
            SMSG_SPELL_PREPARE,
            &mapping,
        )],
        ..Default::default()
    };
    correlate_event(&evidence, &mut event);
    assert_eq!(event.client_cast_id, Some(guid(41)));
}

#[test]
fn go_after_failure_cannot_pass_an_ordered_failure_expectation() {
    let mut evidence = Evidence {
        events: vec![
            decode_event(
                0,
                Connection::Instance,
                SMSG_CAST_FAILED,
                &failed_body(guid(42)),
            ),
            decode_event(
                1,
                Connection::Instance,
                SMSG_SPELL_GO,
                &spell_cast_body(guid(42), None, true),
            ),
        ],
        expected_rules: vec![expected(ExpectedRule::CastFailed {
            client_cast_id: None,
            server_cast_id: Some(guid(42)),
            spell_id: 133,
            reason: Some(63),
        })],
        ..Default::default()
    };
    evaluate(&mut evidence);
    assert!(evidence.expected_rules[0].matched);
    assert!(!evidence.passed);
    assert!(
        evidence
            .failure
            .as_deref()
            .unwrap()
            .contains("unexpected plan-bound spell_go")
    );
}

#[test]
fn duplicate_start_and_wrong_connection_are_rejected() {
    let rule = ExpectedRule::Start {
        metadata: None,
        client_cast_id: None,
        server_cast_id: Some(guid(42)),
        spell_id: 133,
        target: TargetExpectation::Empty,
        cast_flags: Some(2),
        cast_flags_ex: Some(0),
    };
    for (connections, message) in [
        (
            vec![Connection::Instance, Connection::Instance],
            "duplicate Start",
        ),
        (vec![Connection::Realm], "wrong socket"),
    ] {
        let mut evidence = Evidence {
            events: connections
                .into_iter()
                .enumerate()
                .map(|(sequence, connection)| {
                    decode_event(
                        sequence,
                        connection,
                        SMSG_SPELL_START,
                        &spell_cast_body(guid(42), None, false),
                    )
                })
                .collect(),
            expected_rules: vec![expected(rule.clone())],
            ..Default::default()
        };
        evaluate(&mut evidence);
        assert!(!evidence.passed, "{message}");
    }
    let mut empty = Evidence::default();
    evaluate(&mut empty);
    assert!(
        !empty.passed,
        "process exit and an empty report are not acceptance"
    );
}

#[test]
fn selected_visual_original_id_and_power_are_acceptance_fields() {
    let mut evidence = Evidence {
        events: vec![decode_event(
            0,
            Connection::Instance,
            SMSG_SPELL_START,
            &spell_cast_body(guid(42), None, false),
        )],
        expected_rules: vec![expected(ExpectedRule::Start {
            client_cast_id: None,
            server_cast_id: Some(guid(42)),
            spell_id: 133,
            target: TargetExpectation::Empty,
            cast_flags: Some(2),
            cast_flags_ex: Some(0),
            metadata: Some(CastMetadataExpectation {
                visual_id: Some(77),
                original_cast_id: Some(guid(0)),
                remaining_power: Some(Vec::new()),
                ..Default::default()
            }),
        })],
        ..Default::default()
    };
    evaluate(&mut evidence);
    assert!(evidence.passed);
    evidence.events[0].visual_id = Some(0);
    evaluate(&mut evidence);
    assert!(
        !evidence.passed,
        "correct opcode/identity cannot hide the wrong visual"
    );
}

#[test]
fn plans_distinguish_unproven_observation_and_reject_reused_client_ids() {
    let observer: Plan =
        serde_json::from_str(r#"{"observe_only":true,"timeout_ms":100,"actions":[],"expect":[]}"#)
            .unwrap();
    assert!(plan::validate_plan(&observer).is_ok());
    let empty: Plan =
        serde_json::from_str(r#"{"timeout_ms":100,"actions":[],"expect":[]}"#).unwrap();
    assert!(plan::validate_plan(&empty).is_err());
    let duplicate: Plan = serde_json::from_str(
        r#"{
        "actions":[
            {"action":"cast","spell_id":133,"cast_id":{"low":1,"high":0}},
            {"action":"cast","spell_id":133,"cast_id":{"low":1,"high":0}}
        ],
        "expect":[{"event":"prepare","client_cast_id":{"low":1,"high":0}}]
    }"#,
    )
    .unwrap();
    assert!(plan::validate_plan(&duplicate).is_err());
}

fn guid(low: u64) -> Guid {
    Guid { low, high: 0 }
}

fn spell_cast_body(cast_id: Guid, target: Option<Guid>, is_go: bool) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend(guid(9).packed());
    body.extend(guid(9).packed());
    body.extend(cast_id.packed());
    body.extend(Guid { low: 0, high: 0 }.packed());
    body.extend(133i32.to_le_bytes());
    body.extend(77u32.to_le_bytes());
    body.extend(0x2u32.to_le_bytes());
    body.extend(0u32.to_le_bytes());
    body.extend(1u32.to_le_bytes());
    body.extend(0u32.to_le_bytes());
    body.extend(0f32.to_le_bytes());
    body.push(0);
    body.extend(0u32.to_le_bytes());
    body.extend(0u32.to_le_bytes());
    body.extend(0u32.to_le_bytes());
    body.push(0);
    body.extend(Guid { low: 0, high: 0 }.packed());
    body.extend([0u8; 10]);
    let mut target_header = [0u8; 5];
    if let Some(target) = target {
        write_msb_bits(&mut target_header, 0, 28, 2);
        body.extend(target_header);
        body.extend(target.packed());
    } else {
        body.extend(target_header);
        body.extend(Guid { low: 0, high: 0 }.packed());
    }
    body.extend(Guid { low: 0, high: 0 }.packed());
    if is_go {
        body.push(0);
    }
    body
}

#[test]
fn cast_request_preserves_empty_and_unit_target_wire_shapes() {
    let empty = build_cast_spell_payload(133, guid(1), None);
    let unit = build_cast_spell_payload(133, guid(1), Some(guid(22)));
    let target_offset = empty.len() - 9;
    assert_eq!(&empty[target_offset..target_offset + 5], &[0; 5]);
    assert_eq!(&unit[target_offset..target_offset + 5], &[0, 0, 0, 0x20, 0]);
    assert_ne!(empty, unit);
    let mut explicit_empty = empty.clone();
    explicit_empty[target_offset + 3] = 0x20;
    assert_eq!(
        build_cast_spell_payload(133, guid(1), Some(Guid { low: 0, high: 0 })),
        explicit_empty
    );
    let corpse = Guid {
        low: 1,
        high: 14 << 58,
    };
    let corpse_request = build_cast_spell_payload(133, guid(1), Some(corpse));
    let mut expected = empty[..target_offset].to_vec();
    expected.extend([0, 0x08, 0, 0, 0]); // 28-bit TARGET_FLAG_CORPSE_ALLY
    expected.extend(corpse.packed());
    expected.extend([0, 0]); // Item GUID remains empty.
    assert_eq!(corpse_request, expected);
    let mut expected_unit = empty[..target_offset].to_vec();
    expected_unit.extend([0, 0, 0, 0x20, 0]);
    expected_unit.extend(guid(22).packed());
    expected_unit.extend([0, 0]);
    assert_eq!(unit, expected_unit, "ordinary unit bytes stay unchanged");
}

#[test]
fn corpse_ally_expectation_requires_corpse_flag_exact_guid_and_empty_item() {
    let corpse = Guid {
        low: 1,
        high: 14 << 58,
    };
    let target: TargetExpectation = serde_json::from_value(serde_json::json!({
        "corpse_ally": {"low": corpse.low, "high": corpse.high}
    }))
    .unwrap();
    for (flags, actual_guid, item, matched) in [
        (0x8000, corpse, guid(0), true),
        (0x2, corpse, guid(0), false),
        (0x8000, guid(22), guid(0), false),
        (0x8000, corpse, guid(23), false),
    ] {
        let mut event = decode_event(
            0,
            Connection::Instance,
            SMSG_SPELL_START,
            &spell_cast_body(guid(42), Some(corpse), false),
        );
        let actual = event.target.as_mut().unwrap();
        actual.flags = flags;
        actual.unit = actual_guid;
        actual.item = item;
        let mut evidence = Evidence {
            events: vec![event],
            expected_rules: vec![expected(ExpectedRule::Start {
                client_cast_id: None,
                server_cast_id: Some(guid(42)),
                spell_id: 133,
                target: target.clone(),
                cast_flags: None,
                cast_flags_ex: None,
                metadata: None,
            })],
            ..Default::default()
        };
        evaluate(&mut evidence);
        assert_eq!(evidence.expected_rules[0].matched, matched);
    }
}

#[test]
fn pending_and_active_cancel_requests_use_distinct_cpp_opcodes_and_bodies() {
    let active = build_cancel_cast_payload(Guid { low: 1, high: 0 }, 133);
    assert_eq!(CMSG_CANCEL_QUEUED_SPELL, 0x3182);
    assert_eq!(CMSG_CANCEL_CAST, 0x329F);
    assert_eq!(build_cancel_queued_spell_payload(), Vec::<u8>::new());
    assert_eq!(active, vec![1, 0, 1, 133, 0, 0, 0]);
}

#[test]
fn parser_decodes_prepare_identity_and_optional_sections() {
    let client = guid(41);
    let server = guid(42);
    let mut prepare = client.packed();
    prepare.extend(server.packed());
    let mut evidence = Evidence::default();
    evidence.events.push(decode_event(
        0,
        Connection::Instance,
        SMSG_SPELL_PREPARE,
        &prepare,
    ));
    let mut start = spell_cast_body(server, Some(guid(22)), false);
    let event = decode_event(1, Connection::Instance, SMSG_SPELL_START, &start);
    assert_eq!(event.spell_id, Some(133));
    assert_eq!(event.server_cast_id, Some(server));
    assert_eq!(
        event.target.as_ref().map(|target| target.unit),
        Some(guid(22))
    );
    assert!(event.error.is_none());
    start.clear();
    let empty_go = decode_event(
        2,
        Connection::Instance,
        SMSG_SPELL_GO,
        &spell_cast_body(server, None, true),
    );
    assert_eq!(empty_go.full_combat_log, Some(false));
    assert!(
        empty_go
            .target
            .as_ref()
            .is_some_and(|target| target.flags == 0)
    );
    assert!(evidence.events[0].error.is_none());
}

#[test]
fn parser_decodes_remaining_power_and_target_points_in_cpp_order() {
    let server = guid(42);
    let mut body = Vec::new();
    body.extend(guid(9).packed());
    body.extend(guid(9).packed());
    body.extend(server.packed());
    body.extend(Guid { low: 0, high: 0 }.packed());
    body.extend(133i32.to_le_bytes());
    body.extend(77u32.to_le_bytes());
    body.extend(0x100u32.to_le_bytes());
    body.extend(0u32.to_le_bytes());
    body.extend(123u32.to_le_bytes());
    body.extend(0u32.to_le_bytes());
    body.extend(0f32.to_le_bytes());
    body.push(0);
    body.extend(0u32.to_le_bytes());
    body.extend(0u32.to_le_bytes());
    body.extend(0u32.to_le_bytes());
    body.push(0);
    body.extend(Guid { low: 0, high: 0 }.packed());
    let mut counts = [0u8; 10];
    write_msb_bits(&mut counts, 48, 9, 1);
    write_msb_bits(&mut counts, 58, 16, 1);
    body.extend(counts);
    body.extend([0u8; 5]);
    body.extend(Guid { low: 0, high: 0 }.packed());
    body.extend(Guid { low: 0, high: 0 }.packed());
    body.extend((-250i32).to_le_bytes());
    body.push(3u8);
    body.extend(Guid { low: 0, high: 0 }.packed());
    body.extend(1.25f32.to_le_bytes());
    body.extend((-2.5f32).to_le_bytes());
    body.extend(3.75f32.to_le_bytes());
    body.push(0);

    let event = decode_event(0, Connection::Instance, SMSG_SPELL_GO, &body);
    assert!(event.error.is_none());
    assert_eq!(event.remaining_power.len(), 1);
    assert_eq!(event.remaining_power[0].amount, -250);
    assert_eq!(event.remaining_power[0].power_type, 3);
    assert_eq!(event.target_points.len(), 1);
    assert_eq!(event.target_points[0].x, 1.25);
    assert_eq!(event.target_points[0].y, -2.5);
    assert_eq!(event.target_points[0].z, 3.75);
}

#[test]
fn expected_rules_require_prepare_bound_identity_and_order() {
    let client = guid(41);
    let server = guid(42);
    let mut prepare = client.packed();
    prepare.extend(server.packed());
    let events = vec![
        decode_event(0, Connection::Instance, SMSG_SPELL_PREPARE, &prepare),
        decode_event(
            1,
            Connection::Instance,
            SMSG_SPELL_START,
            &spell_cast_body(server, None, false),
        ),
        decode_event(
            2,
            Connection::Instance,
            SMSG_SPELL_GO,
            &spell_cast_body(server, None, true),
        ),
    ];
    let mut evidence = Evidence {
        events,
        expected_rules: vec![
            ExpectedFact {
                rule: ExpectedRule::Prepare {
                    client_cast_id: client,
                    server_cast_id: Some(server),
                },
                matched: false,
                event_sequence: None,
                detail: String::new(),
            },
            ExpectedFact {
                rule: ExpectedRule::Start {
                    metadata: None,
                    client_cast_id: Some(client),
                    server_cast_id: None,
                    spell_id: 133,
                    target: TargetExpectation::Empty,
                    cast_flags: Some(2),
                    cast_flags_ex: Some(0),
                },
                matched: false,
                event_sequence: None,
                detail: String::new(),
            },
            ExpectedFact {
                rule: ExpectedRule::Go {
                    metadata: None,
                    client_cast_id: Some(client),
                    server_cast_id: None,
                    spell_id: 133,
                    target: TargetExpectation::Empty,
                    cast_flags: Some(2),
                    cast_flags_ex: Some(0),
                    hit_targets: Some(0),
                    miss_targets: Some(0),
                    full_combat_log: Some(false),
                },
                matched: false,
                event_sequence: None,
                detail: String::new(),
            },
        ],
        ..Evidence::default()
    };
    let identities = prepare_identity_map(&evidence.events);
    for event in &mut evidence.events {
        if event.client_cast_id.is_none() {
            event.client_cast_id = identities
                .get(&event.server_cast_id.unwrap_or(Guid { low: 0, high: 0 }))
                .copied();
        }
    }
    evaluate(&mut evidence);
    assert!(evidence.passed);
    assert_eq!(
        evidence
            .expected_rules
            .iter()
            .map(|rule| rule.event_sequence)
            .collect::<Vec<_>>(),
        vec![Some(0), Some(1), Some(2)]
    );
}

#[test]
fn observer_without_prepare_requires_explicit_server_cast_id() {
    let server = guid(42);
    let event = decode_event(
        0,
        Connection::Instance,
        SMSG_SPELL_START,
        &spell_cast_body(server, None, false),
    );
    let mut evidence = Evidence {
        events: vec![event],
        expected_rules: vec![ExpectedFact {
            rule: ExpectedRule::Start {
                metadata: None,
                client_cast_id: None,
                server_cast_id: Some(server),
                spell_id: 133,
                target: TargetExpectation::Empty,
                cast_flags: Some(2),
                cast_flags_ex: Some(0),
            },
            matched: false,
            event_sequence: None,
            detail: String::new(),
        }],
        ..Evidence::default()
    };
    evaluate(&mut evidence);
    assert!(evidence.passed);
    assert_eq!(evidence.expected_rules[0].event_sequence, Some(0));

    evidence.expected_rules[0].rule = ExpectedRule::Start {
        metadata: None,
        client_cast_id: Some(guid(41)),
        server_cast_id: None,
        spell_id: 133,
        target: TargetExpectation::Empty,
        cast_flags: Some(2),
        cast_flags_ex: Some(0),
    };
    evaluate(&mut evidence);
    assert!(!evidence.passed);
    assert!(evidence.expected_rules[0].event_sequence.is_none());
}

#[test]
fn failure_packets_keep_distinct_reason_widths_and_identity() {
    let caster = guid(9);
    let cast = guid(41);
    let mut failure = caster.packed();
    failure.extend(cast.packed());
    failure.extend(133i32.to_le_bytes());
    failure.extend(77u32.to_le_bytes());
    failure.extend(0x1234u16.to_le_bytes());
    let failure_event = decode_event(0, Connection::Instance, SMSG_SPELL_FAILURE, &failure);
    assert_eq!(failure_event.reason, Some(0x1234));
    let mut other = caster.packed();
    other.extend(cast.packed());
    other.extend(133u32.to_le_bytes());
    other.extend(77u32.to_le_bytes());
    other.push(0x56);
    let other_event = decode_event(1, Connection::Instance, SMSG_SPELL_FAILED_OTHER, &other);
    assert_eq!(other_event.reason, Some(0x56));
    assert_eq!(other_event.cast_id, Some(cast));
    assert_eq!(
        other_event.client_cast_id, None,
        "a failure alone cannot reveal the client ID"
    );
}

fn prepare_body(client: Guid, server: Guid) -> Vec<u8> {
    let mut bytes = client.packed();
    bytes.extend(server.packed());
    bytes
}

fn spell_failure_body(cast: Guid, reason: u16) -> Vec<u8> {
    let mut bytes = guid(9).packed();
    bytes.extend(cast.packed());
    bytes.extend(133i32.to_le_bytes());
    bytes.extend(77u32.to_le_bytes());
    bytes.extend(reason.to_le_bytes());
    bytes
}

fn start_rule(server: Guid) -> ExpectedRule {
    ExpectedRule::Start {
        metadata: None,
        client_cast_id: None,
        server_cast_id: Some(server),
        spell_id: 133,
        target: TargetExpectation::Empty,
        cast_flags: Some(2),
        cast_flags_ex: Some(0),
    }
}

fn plan_rejected(json: &str) -> bool {
    match serde_json::from_str::<Plan>(json) {
        Ok(plan) => plan::validate_plan(&plan).is_err(),
        Err(_) => true,
    }
}

/// Positive shape for every scripted action and every expectation variant, then
/// the bounded/identity rejections the evaluator depends on.
#[test]
fn plan_validation_accepts_the_action_matrix_and_rejects_malformed_plans() {
    let accepted: Plan = serde_json::from_str(
        r#"{
        "timeout_ms": 3000,
        "actions": [
            {"action":"cast","spell_id":133,"cast_id":{"low":41,"high":0}},
            {"action":"wait","milliseconds":400},
            {"action":"cast","spell_id":133,"cast_id":{"low":42,"high":0},"target":{"low":22,"high":0}},
            {"action":"cancel","phase":"active","cast_id":{"low":42,"high":0},"spell_id":133},
            {"action":"cancel","phase":"pending","cast_id":{"low":41,"high":0},"spell_id":133}
        ],
        "expect": [
            {"event":"prepare","client_cast_id":{"low":41,"high":0},"server_cast_id":{"low":90,"high":0}},
            {"event":"start","client_cast_id":{"low":41,"high":0},"spell_id":133,"target":"empty"},
            {"event":"go","server_cast_id":{"low":90,"high":0},"spell_id":133,"target":{"unit":{"low":22,"high":0}}},
            {"event":"cast_failed","client_cast_id":{"low":42,"high":0},"spell_id":133,"reason":63},
            {"event":"spell_failure","server_cast_id":{"low":90,"high":0},"spell_id":133,"reason":40},
            {"event":"spell_failed_other","server_cast_id":{"low":90,"high":0},"spell_id":133,"reason":8}
        ]
    }"#,
    )
    .expect("the documented action matrix must parse");
    plan::validate_plan(&accepted).expect("the documented action matrix must validate");
    assert_eq!(accepted.actions.len(), 5);
    assert_eq!(accepted.expect.len(), 6);
    assert!(!accepted.observe_only);
    assert!(matches!(
        accepted.actions[3],
        Action::Cancel {
            phase: CancelPhase::Active,
            ..
        }
    ));
    assert!(matches!(
        accepted.actions[4],
        Action::Cancel {
            phase: CancelPhase::Pending,
            ..
        }
    ));
    let defaulted: Plan = serde_json::from_str(
        r#"{"actions":[],"expect":[{"event":"prepare","client_cast_id":{"low":1,"high":0}}]}"#,
    )
    .unwrap();
    plan::validate_plan(&defaulted).unwrap();
    assert_eq!(defaulted.timeout_ms, DEFAULT_PLAN_TIMEOUT_MS);

    let expect_one = r#""expect":[{"event":"prepare","client_cast_id":{"low":1,"high":0}}]"#;
    for (label, json) in [
        (
            "zero timeout",
            format!(r#"{{"timeout_ms":0,"actions":[],{expect_one}}}"#),
        ),
        (
            "timeout above the bounded maximum",
            format!(
                r#"{{"timeout_ms":{},"actions":[],{expect_one}}}"#,
                MAX_PLAN_TIMEOUT_MS + 1
            ),
        ),
        (
            "empty cast id",
            format!(
                r#"{{"actions":[{{"action":"cast","spell_id":133,"cast_id":{{"low":0,"high":0}}}}],{expect_one}}}"#
            ),
        ),
        (
            "non-positive cast spell id",
            format!(
                r#"{{"actions":[{{"action":"cast","spell_id":0,"cast_id":{{"low":1,"high":0}}}}],{expect_one}}}"#
            ),
        ),
        (
            "explicit but empty unit target",
            format!(
                r#"{{"actions":[{{"action":"cast","spell_id":133,"cast_id":{{"low":1,"high":0}},"target":{{"low":0,"high":0}}}}],{expect_one}}}"#
            ),
        ),
        (
            "cancel without a spell id",
            format!(
                r#"{{"actions":[{{"action":"cancel","phase":"active","cast_id":{{"low":1,"high":0}},"spell_id":0}}],{expect_one}}}"#
            ),
        ),
        (
            "cancel without a cast id",
            format!(
                r#"{{"actions":[{{"action":"cancel","phase":"pending","cast_id":{{"low":0,"high":0}},"spell_id":133}}],{expect_one}}}"#
            ),
        ),
        (
            "wait above the bounded maximum",
            format!(
                r#"{{"actions":[{{"action":"wait","milliseconds":{}}}],{expect_one}}}"#,
                MAX_WAIT_MS + 1
            ),
        ),
        (
            "observe_only with actions",
            r#"{"observe_only":true,"actions":[{"action":"wait","milliseconds":10}],"expect":[]}"#
                .to_string(),
        ),
        (
            "observe_only with expectations",
            format!(r#"{{"observe_only":true,"actions":[],{expect_one}}}"#),
        ),
        (
            "prepare without a client cast id",
            r#"{"actions":[],"expect":[{"event":"prepare","client_cast_id":{"low":0,"high":0}}]}"#
                .to_string(),
        ),
        (
            "start without any identity",
            r#"{"actions":[],"expect":[{"event":"start","spell_id":133,"target":"empty"}]}"#
                .to_string(),
        ),
        (
            "go without a positive spell id",
            r#"{"actions":[],"expect":[{"event":"go","server_cast_id":{"low":1,"high":0},"spell_id":0,"target":"empty"}]}"#
                .to_string(),
        ),
        (
            "unknown plan field",
            format!(r#"{{"unexpected":1,"actions":[],{expect_one}}}"#),
        ),
        (
            "unknown action",
            format!(r#"{{"actions":[{{"action":"jump"}}],{expect_one}}}"#),
        ),
        (
            "unknown expect event",
            r#"{"actions":[],"expect":[{"event":"channel","spell_id":133}]}"#.to_string(),
        ),
    ] {
        assert!(plan_rejected(&json), "{label} must be rejected");
    }
}

/// `observe_only` collection is never acceptance, even if its facts happen to
/// satisfy expectations that the loader would have refused.
#[test]
fn observe_only_collection_never_reports_pass() {
    let server = guid(42);
    let events = vec![decode_event(
        0,
        Connection::Instance,
        SMSG_SPELL_START,
        &spell_cast_body(server, None, false),
    )];
    let mut accepted = Evidence {
        events: events.clone(),
        expected_rules: vec![expected(start_rule(server))],
        logout_confirmed: true,
        ..Evidence::default()
    };
    evaluate(&mut accepted);
    assert!(accepted.passed, "the caster contrast case must pass");

    let mut observed = Evidence {
        observe_only: true,
        events,
        expected_rules: vec![expected(start_rule(server))],
        logout_confirmed: true,
        ..Evidence::default()
    };
    evaluate(&mut observed);
    assert!(observed.expected_rules[0].matched);
    assert!(!observed.passed, "collection is never acceptance");

    let mut collected = Evidence {
        observe_only: true,
        logout_confirmed: true,
        ..Evidence::default()
    };
    evaluate(&mut collected);
    assert!(!collected.passed);
}

/// A logout on the wrong socket, with a payload, or absent altogether fails the
/// run even when every cast expectation matched.
#[test]
fn missing_or_misrouted_logout_complete_fails_the_run() {
    assert_eq!(
        logout_complete_route(Connection::Realm, &[]).unwrap(),
        "realm"
    );
    let instance = logout_complete_route(Connection::Instance, &[])
        .unwrap_err()
        .to_string();
    assert!(instance.contains("instance connection"), "{instance}");
    let payload = logout_complete_route(Connection::Realm, &[0])
        .unwrap_err()
        .to_string();
    assert!(payload.contains("empty body"), "{payload}");

    let server = guid(42);
    let base = Evidence {
        events: vec![decode_event(
            0,
            Connection::Instance,
            SMSG_SPELL_START,
            &spell_cast_body(server, None, false),
        )],
        expected_rules: vec![expected(start_rule(server))],
        ..Evidence::default()
    };
    let mut missing = base.clone();
    missing.logout_request_completed = true;
    missing.finish_completed = true;
    finalize_logout(&mut missing);
    assert!(missing.expected_rules[0].matched);
    assert!(!missing.passed);
    assert_eq!(
        missing.failure.as_deref(),
        Some("normal logout was not confirmed")
    );

    let mut confirmed = Evidence {
        finish_completed: true,
        logout_request_completed: true,
        logout_confirmed: true,
        logout_route: Some("realm".to_string()),
        ..base
    };
    finalize_logout(&mut confirmed);
    assert!(confirmed.passed);

    let mut not_written = confirmed.clone();
    not_written.logout_request_completed = false;
    finalize_finish(&mut not_written);
    assert!(!not_written.passed);
    assert!(
        not_written
            .failure
            .as_deref()
            .unwrap()
            .contains("logout request was not locally written")
    );
}

fn correlated(events: Vec<ObservedEvent>, expected_rules: Vec<ExpectedFact>) -> Evidence {
    let mut evidence = Evidence {
        events,
        expected_rules,
        logout_confirmed: true,
        ..Evidence::default()
    };
    // Reproduce the per-packet correlation `collect_until` performs at runtime.
    for index in 0..evidence.events.len() {
        let mut event = evidence.events[index].clone();
        correlate_event(&evidence, &mut event);
        evidence.events[index] = event;
    }
    evidence
}

/// The hardening rejects every plan-bound cast packet that no expectation
/// consumed, and only those: ambient traffic for another identity still passes.
#[test]
fn unexpected_plan_bound_cast_events_fail_while_unrelated_traffic_passes() {
    let client = guid(41);
    let server = guid(42);
    let rules = || {
        vec![
            expected(ExpectedRule::Prepare {
                client_cast_id: client,
                server_cast_id: Some(server),
            }),
            expected(ExpectedRule::Go {
                metadata: None,
                client_cast_id: Some(client),
                server_cast_id: None,
                spell_id: 133,
                target: TargetExpectation::Empty,
                cast_flags: Some(2),
                cast_flags_ex: Some(0),
                hit_targets: Some(0),
                miss_targets: Some(0),
                full_combat_log: Some(false),
            }),
        ]
    };
    let prepare = || {
        decode_event(
            0,
            Connection::Instance,
            SMSG_SPELL_PREPARE,
            &prepare_body(client, server),
        )
    };
    let go = |sequence| {
        decode_event(
            sequence,
            Connection::Instance,
            SMSG_SPELL_GO,
            &spell_cast_body(server, None, true),
        )
    };

    let mut clean = correlated(vec![prepare(), go(1)], rules());
    evaluate(&mut clean);
    assert!(clean.passed, "{:?}", clean.failure);

    let mut extra_start = correlated(
        vec![
            prepare(),
            go(1),
            decode_event(
                2,
                Connection::Instance,
                SMSG_SPELL_START,
                &spell_cast_body(server, None, false),
            ),
        ],
        rules(),
    );
    evaluate(&mut extra_start);
    assert!(!extra_start.passed);
    assert!(
        extra_start
            .failure
            .as_deref()
            .unwrap()
            .contains("unexpected plan-bound spell_start"),
        "{:?}",
        extra_start.failure
    );

    let mut duplicate_mapping = correlated(
        vec![
            prepare(),
            go(1),
            decode_event(
                2,
                Connection::Instance,
                SMSG_SPELL_PREPARE,
                &prepare_body(client, guid(43)),
            ),
        ],
        rules(),
    );
    evaluate(&mut duplicate_mapping);
    assert!(!duplicate_mapping.passed);
    assert!(
        duplicate_mapping
            .failure
            .as_deref()
            .unwrap()
            .contains("unexpected plan-bound spell_prepare"),
        "{:?}",
        duplicate_mapping.failure
    );

    // A cast for an identity this plan never bound is ambient traffic.
    let mut unrelated = correlated(
        vec![
            prepare(),
            decode_event(
                1,
                Connection::Instance,
                SMSG_SPELL_START,
                &spell_cast_body(guid(99), None, false),
            ),
            go(2),
        ],
        rules(),
    );
    evaluate(&mut unrelated);
    assert!(unrelated.passed, "{:?}", unrelated.failure);
}
