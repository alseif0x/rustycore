//! Recipient and combat-log format checks for Player spell publication.

use super::*;
use crate::handlers::test_support::session_helpers::{
    active_spell_cast_snapshot, make_inv_item_obj,
};
use wow_constants::SpellCastResult;
use wow_data::spell_db2::{
    SpellCategoriesEntry, SpellCategoriesStore, SpellCategoryStore, SpellCooldownsEntry,
    SpellCooldownsStore, SpellMiscStore,
};

#[test]
fn player_damage_log_reaches_only_visible_observers_in_their_combat_log_format() {
    verify_player_spell_publication_with_logging(true, false, true);
}

#[test]
fn player_damage_log_uses_each_caster_and_observer_combat_log_format() {
    verify_player_spell_publication_with_logging(true, true, false);
}

pub(super) fn verify_player_spell_publication(damage_log: bool) {
    verify_player_spell_publication_with_logging(damage_log, false, true);
}

fn verify_player_spell_publication_with_logging(
    damage_log: bool,
    source_advanced_combat_logging: bool,
    observer_advanced_combat_logging: bool,
) {
    let canonical = shared_canonical_map_manager();
    let source_guid = ObjectGuid::create_player(1, 58_907);
    let visible_guid = ObjectGuid::create_player(1, 58_908);
    let hidden_guid = ObjectGuid::create_player(1, 58_909);
    let other_map_guid = ObjectGuid::create_player(1, 58_910);
    let receiver_guid = ObjectGuid::create_player(1, 58_911);
    let source_position = Position::ZERO;
    let (mut source, _, source_rx) = make_session();
    install_canonical_player(
        &mut source,
        &canonical,
        source_guid,
        571,
        0,
        source_position,
    );

    attach_publication_test_player(&canonical, visible_guid, source_position, 571, 0);
    attach_publication_test_player(&canonical, hidden_guid, source_position, 571, 0);
    attach_publication_test_player(&canonical, other_map_guid, source_position, 571, 1);

    let registry = Arc::new(PlayerRegistry::new());
    assert!(registry.bind_canonical_map_manager(Arc::clone(&canonical)));
    source.set_player_registry(Arc::clone(&registry));

    let visible_durable = Arc::new(Mutex::new(DurableCreatureRuntimeCommandsLikeCpp::default()));
    let hidden_durable = Arc::new(Mutex::new(DurableCreatureRuntimeCommandsLikeCpp::default()));
    let other_map_durable = Arc::new(Mutex::new(DurableCreatureRuntimeCommandsLikeCpp::default()));
    let visible_set = SharedClientVisibleGuidsLikeCpp::default();
    visible_set.insert(source_guid);
    let visible_info = player_registration_info(
        visible_guid,
        flume::unbounded().0,
        571,
        0,
        source_position,
        visible_set.clone(),
        Arc::clone(&visible_durable),
    );
    visible_info.advanced_combat_logging_enabled_like_cpp.store(
        observer_advanced_combat_logging,
        std::sync::atomic::Ordering::Relaxed,
    );
    let visible_registration =
        registry.register_or_replace(visible_guid, visible_info, Default::default());
    registry.register_or_replace(
        hidden_guid,
        player_registration_info(
            hidden_guid,
            flume::unbounded().0,
            571,
            0,
            source_position,
            SharedClientVisibleGuidsLikeCpp::default(),
            Arc::clone(&hidden_durable),
        ),
        Default::default(),
    );
    registry.register_or_replace(
        other_map_guid,
        player_registration_info(
            other_map_guid,
            flume::unbounded().0,
            571,
            1,
            source_position,
            visible_set.clone(),
            Arc::clone(&other_map_durable),
        ),
        Default::default(),
    );

    let source_revision = canonical
        .lock()
        .unwrap()
        .player_active_residence_revision_like_cpp(source.core.player_handle_like_cpp.unwrap())
        .unwrap()
        .1;
    source
        .core
        .flags
        .advanced_combat_logging_enabled_like_cpp
        .store(
            source_advanced_combat_logging,
            std::sync::atomic::Ordering::Relaxed,
        );
    let (packet, observer_packet) = if damage_log {
        use wow_world_spell::SpellbookHostLikeCpp;
        let log = wow_packet::packets::combat::SpellNonMeleeDamageLog {
            target: ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 571, 0, 123, 191),
            caster: source_guid,
            cast_id: ObjectGuid::new(6, 0xA1),
            spell_id: TEST_SPELL_ID,
            visual_id: 0,
            damage: 13,
            original_damage: 13,
            overkill: -1,
            school_mask: 4,
            absorbed: 0,
            resisted: 0,
            shield_block: 0,
            periodic: false,
            flags: 0,
        };
        let basic_packet = log.to_bytes();
        let full_packet = log.to_full_log_bytes_like_cpp();
        let source_packet = if source_advanced_combat_logging {
            full_packet.clone()
        } else {
            basic_packet.clone()
        };
        let observer_packet = if observer_advanced_combat_logging {
            full_packet
        } else {
            basic_packet
        };
        let (spell, mut hub) = source.split_spell_state_mut();
        spell.publish_player_damage_log_like_cpp(&mut hub, &log);
        (source_packet, observer_packet)
    } else {
        let packet = spell_start_bytes(source_guid);
        publish_cast_frame(
            &mut source,
            SpellCastMetadata {
                client_cast_id: Some(ObjectGuid::new(6, 0xA1)),
                prepared_residence_revision: Some(source_revision),
                from_client: true,
                ..Default::default()
            },
            packet.clone(),
        );
        (packet.clone(), packet)
    };
    assert_eq!(source_rx.try_recv().unwrap(), packet);

    let command = match visible_durable.lock().unwrap().drain_like_cpp().as_slice() {
        [SessionCommand::SendPlayerSpellIfVisibleLikeCpp(command)] => command.clone(),
        commands => panic!("expected one visible player spell command, got {commands:?}"),
    };
    assert_eq!(command.map_id, 571);
    assert_eq!(command.instance_id, 0);
    assert_eq!(command.packet_bytes, observer_packet);
    assert!(command.committed_visibility_like_cpp.contains(&source_guid));
    assert!(hidden_durable.lock().unwrap().drain_like_cpp().is_empty());
    assert!(
        other_map_durable
            .lock()
            .unwrap()
            .drain_like_cpp()
            .is_empty()
    );

    let replacement_durable =
        Arc::new(Mutex::new(DurableCreatureRuntimeCommandsLikeCpp::default()));
    let replacement_registration = registry.register_or_replace(
        visible_guid,
        player_registration_info(
            visible_guid,
            flume::unbounded().0,
            571,
            0,
            source_position,
            visible_set.clone(),
            Arc::clone(&replacement_durable),
        ),
        Default::default(),
    );
    assert_ne!(visible_registration, replacement_registration);
    assert!(
        !registry.publish_current_player_spell_if_visible(visible_registration, command.clone()),
        "a reconnect cannot receive the prior incarnation's publication"
    );
    assert!(
        replacement_durable
            .lock()
            .unwrap()
            .drain_like_cpp()
            .is_empty()
    );

    let (mut receiver, _, receiver_rx) = make_session();
    install_canonical_player(
        &mut receiver,
        &canonical,
        receiver_guid,
        571,
        0,
        source_position,
    );
    receiver.set_state(SessionState::LoggedIn);
    let receiver_visibility = SharedClientVisibleGuidsLikeCpp::default();
    receiver_visibility.insert(source_guid);
    receiver.core.client_visible_guids_like_cpp = receiver_visibility.clone();
    publish_player_cast(
        &mut receiver,
        SendPlayerSpellIfVisibleLikeCppCommand {
            map_id: 571,
            instance_id: 0,
            packet_bytes: observer_packet.clone(),
            committed_visibility_like_cpp: receiver_visibility.clone(),
        },
    );
    assert_eq!(receiver_rx.try_recv().unwrap(), observer_packet);

    publish_player_cast(
        &mut receiver,
        SendPlayerSpellIfVisibleLikeCppCommand {
            map_id: 571,
            instance_id: 1,
            packet_bytes: spell_start_bytes(source_guid),
            committed_visibility_like_cpp: receiver_visibility.clone(),
        },
    );
    let unrelated_visibility = SharedClientVisibleGuidsLikeCpp::default();
    unrelated_visibility.insert(source_guid);
    publish_player_cast(
        &mut receiver,
        SendPlayerSpellIfVisibleLikeCppCommand {
            map_id: 571,
            instance_id: 0,
            packet_bytes: spell_start_bytes(source_guid),
            committed_visibility_like_cpp: unrelated_visibility,
        },
    );
    assert!(receiver_rx.try_recv().is_err());
}

fn attach_publication_test_player(
    canonical: &SharedCanonicalMapManager,
    guid: ObjectGuid,
    position: Position,
    map_id: u32,
    instance_id: u32,
) {
    let mut player = Box::new(wow_entities::Player::new(Some(1), false));
    player.unit_mut().world_mut().object_mut().create(guid);

    let mut canonical = canonical.lock().unwrap();
    canonical.create_map_entry(map_id, instance_id, 0, wow_map::ManagedMapKind::World);
    let handle = canonical
        .install_detached_player_like_cpp(player)
        .expect("publication observer gets a canonical detached Player");
    canonical
        .attach_player_like_cpp(handle, wow_map::MapKey::new(map_id, instance_id), position)
        .expect("publication observer attaches through the canonical map owner");
}

#[test]
fn server_normal_physical_item_publication_keeps_actor_in_caster_unit() {
    let (mut session, _, send_rx) = make_session();
    let canonical = shared_canonical_map_manager();
    let actor = ObjectGuid::create_player(1, 58_933);
    install_canonical_player(&mut session, &canonical, actor, 571, 0, Position::ZERO);
    let item = ObjectGuid::create_item(1, 58_934);
    let handle = session.core.player_handle_like_cpp.unwrap();
    let revision = canonical
        .lock()
        .unwrap()
        .player_active_residence_revision_like_cpp(handle)
        .unwrap()
        .1;
    let spell = minimal_spell();
    let metadata = SpellCastMetadata {
        server_normal_cast_like_cpp: true,
        prepared_residence_revision: Some(revision),
        cast_item_entry: Some(9001),
        cast_item_guid: Some(item),
        cast_item_level: Some(123),
        ..SpellCastMetadata::default()
    };
    let cast = SpellCastState {
        spell_id: spell.spell_id,
        target_guid: actor,
        target_data: Default::default(),
        cast_id: ObjectGuid::new(6, 0xCA57),
        cast_start_time: std::time::Instant::now(),
        cast_time_ms: 0,
        spell_visual: Default::default(),
        metadata,
    };
    <WorldSession as crate::player_cast::Runtime>::start(&mut session, &cast, &spell);
    let start = send_rx.try_recv().expect("server-normal SpellStart");
    let mut start_payload = WorldPacket::from_bytes(&start[2..]);
    assert_eq!(start_payload.read_packed_guid().unwrap(), item);
    assert_eq!(start_payload.read_packed_guid().unwrap(), actor);
    assert!(
        send_rx.try_recv().is_err(),
        "normal StartCooldown has no unconditional CooldownEvent publication"
    );

    let (go_data, _) = player_cast_pub(
        &session,
        &spell,
        &metadata,
        crate::session::player_cast::wire::PlayerCastPublicationPhaseLikeCpp::Go,
    );
    let go = wow_packet::packets::spell::SpellGoPkt {
        cast_data: go_data,
        caster: item,
        cast_id: ObjectGuid::new(6, 0xCA57),
        original_cast_id: ObjectGuid::EMPTY,
        spell_id: spell.spell_id,
        visual: Default::default(),
        cast_flags: 0,
        cast_flags_ex: 0,
        cast_time_ms: 0,
        target: Default::default(),
        hit_targets: Vec::new(),
        miss_targets: Vec::new(),
    }
    .to_bytes();
    let mut payload = WorldPacket::from_bytes(&go[2..]);
    assert_eq!(payload.read_packed_guid().unwrap(), item);
    assert_eq!(payload.read_packed_guid().unwrap(), actor);
}

pub(super) fn decode_spell_start_target_data_like_cpp(
    bytes: &[u8],
    expected_spell_id: i32,
) -> wow_packet::packets::spell::SpellTargetData {
    let mut packet = WorldPacket::from_bytes(bytes);
    assert_eq!(
        packet.read_uint16().expect("SpellStart opcode"),
        ServerOpcodes::SpellStart as u16
    );
    for field in ["caster", "caster unit", "cast id", "original cast id"] {
        packet.read_packed_guid().expect(field);
    }
    assert_eq!(packet.read_int32().expect("spell id"), expected_spell_id);
    wow_packet::packets::spell::SpellCastVisual::read(&mut packet).expect("spell visual");
    packet.read_uint32().expect("cast flags");
    packet.read_uint32().expect("cast flags ex");
    packet.read_uint32().expect("cast time");
    packet.read_int32().expect("missile travel time");
    packet.read_float().expect("missile pitch");
    packet.read_uint8().expect("destination cast index");
    packet.read_uint32().expect("immunity school");
    packet.read_uint32().expect("immunity value");
    packet.read_uint32().expect("heal prediction points");
    packet.read_uint8().expect("heal prediction type");
    packet.read_packed_guid().expect("heal prediction beacon");
    packet.read_bits(16).expect("hit target count");
    packet.read_bits(16).expect("miss target count");
    packet.read_bits(16).expect("miss status count");
    packet.read_bits(9).expect("remaining power count");
    packet.read_bit().expect("remaining runes presence");
    packet.read_bits(16).expect("target point count");
    packet.read_bit().expect("ammo display presence");
    packet.read_bit().expect("ammo inventory presence");
    wow_packet::packets::spell::SpellTargetData::read(&mut packet).expect("SpellStart target data")
}

/// Read `SpellCastData::CastFlags` out of a serialized Start/Go frame.
pub(super) fn cast_flags_of(bytes: &[u8]) -> u32 {
    let mut pkt = wow_packet::WorldPacket::from_bytes(&bytes[2..]);
    for field in ["CasterGUID", "CasterUnit", "CastID", "OriginalCastID"] {
        pkt.read_packed_guid().unwrap_or_else(|_| panic!("{field}"));
    }
    pkt.read_int32().expect("SpellID");
    wow_packet::packets::spell::SpellCastVisual::read(&mut pkt).expect("Visual");
    pkt.read_uint32().expect("CastFlags")
}

/// The residence fence covers any prepared cast that carries a residence
/// stamp, not only a normal client request: a server-triggered timed cast
/// prepared before a transfer must not launch after reentry either.
#[test]
fn reentry_denies_a_residence_stamped_server_triggered_cast_like_cpp() {
    let (mut session, _, _send_rx) = make_session();
    let canonical = shared_canonical_map_manager();
    let guid = ObjectGuid::create_player(1, 58_932);
    install_canonical_player(&mut session, &canonical, guid, 571, 0, Position::ZERO);

    let mut cast = prepared_cast(guid, 1);
    // A toy or other server-triggered cast has no client request identity.
    cast.metadata.client_cast_id = None;
    cast.metadata.from_client = false;
    cast.metadata.prepared_residence_revision = Some(0);
    assert!(set_active_cast(&mut session, Some(cast)));

    assert!(
        wow_world_spell::take_ready_player_cast_like_cpp(&mut session).is_none(),
        "a cast stamped with a previous residence cannot launch after reentry"
    );
    assert!(
        active_spell_cast_snapshot(&session).is_none(),
        "the stale prepared cast is dropped rather than retained"
    );
}

#[test]
fn player_power_update_fans_out_to_visible_observers_like_cpp() {
    let canonical = shared_canonical_map_manager();
    let source_guid = ObjectGuid::create_player(1, 58_920);
    let observer_guid = ObjectGuid::create_player(1, 58_921);
    let source_position = Position::ZERO;
    let (mut source, _, source_rx) = make_session();
    install_canonical_player(
        &mut source,
        &canonical,
        source_guid,
        571,
        0,
        source_position,
    );
    set_player_map_pos(&mut source, 571, source_position);
    add_canonical_test_player_on_map(&canonical, observer_guid, source_position, 571, 0);
    let registry = Arc::new(PlayerRegistry::new());
    assert!(registry.bind_canonical_map_manager(Arc::clone(&canonical)));
    source.set_player_registry(Arc::clone(&registry));

    let (observer_send_tx, _observer_send_rx) = flume::unbounded();
    let (observer_command_tx, observer_command_rx) = flume::unbounded();
    let mut observer_info =
        broadcast_info_with_command(observer_guid, observer_send_tx, observer_command_tx);
    observer_info.placement.map_id = 571;
    observer_info.placement.instance_id = 0;
    observer_info.placement.position = source_position;
    let observer_visibility = SharedClientVisibleGuidsLikeCpp::default();
    observer_visibility.insert(source_guid);
    observer_info.client_visible_guids_like_cpp = observer_visibility;
    registry.register_or_replace(observer_guid, observer_info, Default::default());

    send_power_update(&source, source_guid, wow_constants::PowerType::Mana, 42);

    // C++ `Unit::SetPower` sends the owner its own packet first.
    let own = source_rx.try_recv().expect("owner power update");
    assert_eq!(
        u16::from_le_bytes([own[0], own[1]]),
        ServerOpcodes::PowerUpdate as u16
    );
    // ...and `SendMessageToSet(packet, true)` also queues it for observers that
    // already have the source Player at client.
    let command = observer_command_rx
        .try_recv()
        .expect("observer realm-visible power update");
    let SessionCommand::SendRealmIfVisibleLikeCpp(command) = command else {
        panic!("expected SendRealmIfVisibleLikeCpp, got {command:?}");
    };
    assert_eq!(command.source_guid, source_guid);
    assert_eq!(command.map_id, 571);
    assert_eq!(command.instance_id, 0);
    assert_eq!(command.packet_bytes, own);
}

#[tokio::test]
async fn client_reagents_prepare_reject_launch_debit_midcast_removal_and_no_reagent_aura_like_cpp()
{
    let (mut session, _, send_rx) = make_session();
    let canonical = shared_canonical_map_manager();
    let player_guid = ObjectGuid::create_player(1, 61_060);
    let target_guid = test_creature_guid(61_062);
    install_canonical_player(
        &mut session,
        &canonical,
        player_guid,
        571,
        0,
        Position::ZERO,
    );
    super::cast_prerequisites::spawn_creature(
        &canonical,
        target_guid,
        Position::new(5.0, 0.0, 0.0, 0.0),
        true,
    );
    crate::native_death_test_fixtures::prepare(&mut session);
    super::cast_prerequisites::configure_cast_visuals(&mut session);
    set_known_spells(
        &mut session,
        vec![
            super::cast_prerequisites::PREREQ_SPELL_ID,
            super::cast_prerequisites::SIBLING_SPELL_ID,
        ],
    );

    let mut store = SpellStore::new();
    store.insert(
        super::cast_prerequisites::PREREQ_SPELL_ID,
        super::cast_prerequisites::damage_spell(super::cast_prerequisites::PREREQ_SPELL_ID, 0),
    );
    store.insert(
        super::cast_prerequisites::SIBLING_SPELL_ID,
        super::cast_prerequisites::damage_spell(super::cast_prerequisites::SIBLING_SPELL_ID, 1_500),
    );
    store.install_effective_cast_costs_like_cpp(
        wow_data::SpellCastCostStoreLikeCpp::from_effective_rows_like_cpp(
            [
                wow_data::SpellReagentsEntry {
                    id: 1,
                    spell_id: super::cast_prerequisites::PREREQ_SPELL_ID,
                    reagent: [
                        super::cast_prerequisites::REAGENT_ITEM_ENTRY as i32,
                        0,
                        0,
                        0,
                        0,
                        0,
                        0,
                        0,
                    ],
                    reagent_count: [2, 0, 0, 0, 0, 0, 0, 0],
                },
                wow_data::SpellReagentsEntry {
                    id: 2,
                    spell_id: super::cast_prerequisites::SIBLING_SPELL_ID,
                    reagent: [
                        super::cast_prerequisites::REAGENT_ITEM_ENTRY as i32,
                        0,
                        0,
                        0,
                        0,
                        0,
                        0,
                        0,
                    ],
                    reagent_count: [2, 0, 0, 0, 0, 0, 0, 0],
                },
            ],
            [],
        ),
    );
    session.set_spell_store(Arc::new(store));

    // 1. Only 1 reagent in backpack (needs 2) -> prepare rejects with Reagents + fail_arg1 = item_id
    let reagent_guid = ObjectGuid::create_item(1, 61_061);
    insert_inv_item(
        &mut session,
        INVENTORY_SLOT_ITEM_START,
        crate::session::InventoryItem {
            guid: reagent_guid,
            entry_id: super::cast_prerequisites::REAGENT_ITEM_ENTRY,
            db_guid: reagent_guid.counter() as u64,
            inventory_type: Some(wow_constants::InventoryType::NonEquip as u8),
        },
    );
    let stack_one = make_inv_item_obj(
        &session,
        reagent_guid,
        super::cast_prerequisites::REAGENT_ITEM_ENTRY,
        player_guid,
        1,
        0,
        ItemContext::None,
        INVENTORY_SLOT_ITEM_START,
    );
    insert_inv_item_obj(&mut session, stack_one);
    session
        .core
        .with_owned_player_mut_like_cpp(|p| {
            p.set_inventory_slot_count(16);
            p.store_top_level_item(INVENTORY_SLOT_ITEM_START, reagent_guid)
                .unwrap();
        })
        .unwrap();
    assert!(crate::player_cast::request(
        &mut session,
        super::cast_prerequisites::cast_request(
            player_guid,
            target_guid,
            super::cast_prerequisites::PREREQ_SPELL_ID,
            60,
            None
        )
    ));
    s14::tick_cast(&mut session).await;
    assert_eq!(
        super::cast_prerequisites::find_cast_failed(&super::cast_prerequisites::drain_frames(
            &send_rx
        )),
        Some((
            SpellCastResult::Reagents as i32,
            super::cast_prerequisites::REAGENT_ITEM_ENTRY as i32,
            0
        ))
    );

    // 2. Give 3 reagents -> instant cast succeeds and debits 2, leaving 1!
    session
        .core
        .with_owned_player_mut_like_cpp(|p| {
            p.inventory_runtime_mut_like_cpp()
                .item_objects_mut()
                .get_mut(&reagent_guid)
                .unwrap()
                .set_count(3);
        })
        .unwrap();
    assert!(crate::player_cast::request(
        &mut session,
        super::cast_prerequisites::cast_request(
            player_guid,
            target_guid,
            super::cast_prerequisites::PREREQ_SPELL_ID,
            61,
            None
        )
    ));
    s14::tick_cast(&mut session).await;
    let frames = super::cast_prerequisites::drain_frames(&send_rx);
    assert!(super::cast_prerequisites::has_opcode(
        &frames,
        ServerOpcodes::SpellGo
    ));
    let remaining = session
        .core
        .with_owned_player_like_cpp(|p| {
            p.inventory_runtime_like_cpp()
                .item_objects()
                .get(&reagent_guid)
                .map(|i| i.count())
        })
        .flatten();
    assert_eq!(
        remaining,
        Some(1),
        "2 of 3 reagents must be debited on launch"
    );

    // 3. Timed cast: start with 2 reagents, drop to 1 mid-cast -> launch fails with Reagents and no SpellGo!
    session
        .core
        .with_owned_player_mut_like_cpp(|p| {
            p.inventory_runtime_mut_like_cpp()
                .item_objects_mut()
                .get_mut(&reagent_guid)
                .unwrap()
                .set_count(2);
        })
        .unwrap();
    assert!(crate::player_cast::request(
        &mut session,
        super::cast_prerequisites::cast_request(
            player_guid,
            target_guid,
            super::cast_prerequisites::SIBLING_SPELL_ID,
            62,
            None
        )
    ));
    s14::tick_cast(&mut session).await;
    assert!(super::cast_prerequisites::has_opcode(
        &super::cast_prerequisites::drain_frames(&send_rx),
        ServerOpcodes::SpellStart
    ));

    session
        .core
        .with_owned_player_mut_like_cpp(|p| {
            p.inventory_runtime_mut_like_cpp()
                .item_objects_mut()
                .get_mut(&reagent_guid)
                .unwrap()
                .set_count(1);
        })
        .unwrap();
    mutate_cast_exec(&mut session, |exec| {
        if let Some(active) = exec.active.as_mut() {
            active.cast_time_ms = 0;
        }
    })
    .unwrap();
    super::cast_prerequisites::tick_active_cast(&mut session).await;
    let late_frames = super::cast_prerequisites::drain_frames(&send_rx);
    assert_eq!(
        super::cast_prerequisites::find_cast_failed(&late_frames),
        Some((
            SpellCastResult::Reagents as i32,
            super::cast_prerequisites::REAGENT_ITEM_ENTRY as i32,
            0
        ))
    );
    assert!(!super::cast_prerequisites::has_opcode(
        &late_frames,
        ServerOpcodes::SpellGo
    ));
}

#[tokio::test]
async fn category_cooldown_charges_and_gcd_not_persisted_as_spell_cooldown_like_cpp() {
    let (mut session, _, send_rx) = make_session();
    let canonical = shared_canonical_map_manager();
    let player_guid = ObjectGuid::create_player(1, 61_070);
    let target_guid = test_creature_guid(61_071);
    install_canonical_player(
        &mut session,
        &canonical,
        player_guid,
        571,
        0,
        Position::ZERO,
    );
    super::cast_prerequisites::spawn_creature(
        &canonical,
        target_guid,
        Position::new(5.0, 0.0, 0.0, 0.0),
        true,
    );
    crate::native_death_test_fixtures::prepare(&mut session);
    session
        .core
        .with_owned_player_mut_like_cpp(|p| {
            let history = &mut p.unit_mut().subsystems_mut().spells.history;
            history.cooldowns_loaded = true;
            history.charges_loaded = true;
        })
        .unwrap();
    super::cast_prerequisites::configure_cast_visuals(&mut session);

    let cat_spell_a = 20_001;
    let cat_spell_b = 20_002;
    let charge_spell = 20_003;
    let gcd_only_spell = 20_004;
    set_known_spells(
        &mut session,
        vec![cat_spell_a, cat_spell_b, charge_spell, gcd_only_spell],
    );

    let exact_keys = [
        (cat_spell_a as u32, 0),
        (cat_spell_b as u32, 0),
        (charge_spell as u32, 0),
        (gcd_only_spell as u32, 0),
    ];
    let mut store = crate::selected_spell_fixtures::canonical_spell_store(exact_keys)
        .hydrate_effective_core_db2_like_cpp(wow_data::EffectiveCoreSpellDb2StoresLikeCpp::new(
            SpellCategoriesStore::from_entries([
                SpellCategoriesEntry {
                    id: 1,
                    spell_id: cat_spell_a as u32,
                    difficulty_id: 0,
                    category: 42,
                    defense_type: 0,
                    dispel_type: 0,
                    mechanic: 0,
                    prevention_type: 0,
                    start_recovery_category: 0,
                    charge_category: 0,
                },
                SpellCategoriesEntry {
                    id: 2,
                    spell_id: cat_spell_b as u32,
                    difficulty_id: 0,
                    category: 42,
                    defense_type: 0,
                    dispel_type: 0,
                    mechanic: 0,
                    prevention_type: 0,
                    start_recovery_category: 0,
                    charge_category: 0,
                },
                SpellCategoriesEntry {
                    id: 3,
                    spell_id: charge_spell as u32,
                    difficulty_id: 0,
                    category: 0,
                    defense_type: 0,
                    dispel_type: 0,
                    mechanic: 0,
                    prevention_type: 0,
                    start_recovery_category: 0,
                    charge_category: 77,
                },
            ]),
            SpellMiscStore::from_entries([]),
            wow_data::spell_db2::SpellEffectDb2Store::from_entries([]),
            wow_data::spell_db2::SpellShapeshiftStore::from_entries([]),
            wow_data::spell_db2::SpellInterruptsStore::from_entries([]),
            wow_data::spell_db2::SpellCastTimesStore::from_entries([]),
            SpellCooldownsStore::from_entries([
                SpellCooldownsEntry {
                    id: 1,
                    spell_id: cat_spell_a as u32,
                    difficulty_id: 0,
                    category_recovery_time: 10_000,
                    recovery_time: 0,
                    start_recovery_time: 0,
                },
                SpellCooldownsEntry {
                    id: 2,
                    spell_id: gcd_only_spell as u32,
                    difficulty_id: 0,
                    category_recovery_time: 0,
                    recovery_time: 0,
                    start_recovery_time: 1_500,
                },
            ]),
            wow_data::spell_db2::SpellCastingRequirementsStore::from_entries([]),
            wow_data::spell_db2::SpellPowerStore::from_entries([]),
            wow_data::spell_db2::SpellPowerDifficultyStore::from_entries([]),
        ));
    store.insert(
        cat_spell_a,
        super::cast_prerequisites::damage_spell(cat_spell_a, 0),
    );
    store.insert(
        cat_spell_b,
        super::cast_prerequisites::damage_spell(cat_spell_b, 0),
    );
    store.insert(
        charge_spell,
        super::cast_prerequisites::damage_spell(charge_spell, 0),
    );
    let mut gcd_spell = super::cast_prerequisites::damage_spell(gcd_only_spell, 0);
    gcd_spell.cooldown_ms = 1_500;
    gcd_spell.recovery_time_ms = 0;
    store.insert(gcd_only_spell, gcd_spell);
    session.set_spell_store(Arc::new(store));
    session.catalogs.spell_catalogs.spell_category_store =
        Some(Arc::new(SpellCategoryStore::from_entries([
            super::cast_prerequisites::category_entry(42, 0, 0),
            super::cast_prerequisites::category_entry(77, 2, 15_000),
        ])));

    // 1. Cast cat_spell_a -> succeeds and starts category 42 cooldown, blocking cat_spell_b!
    assert!(crate::player_cast::request(
        &mut session,
        super::cast_prerequisites::cast_request(player_guid, target_guid, cat_spell_a, 70, None)
    ));
    s14::tick_cast(&mut session).await;
    assert!(super::cast_prerequisites::has_opcode(
        &super::cast_prerequisites::drain_frames(&send_rx),
        ServerOpcodes::SpellGo
    ));

    assert!(crate::player_cast::request(
        &mut session,
        super::cast_prerequisites::cast_request(player_guid, target_guid, cat_spell_b, 71, None)
    ));
    s14::tick_cast(&mut session).await;
    assert_eq!(
        super::cast_prerequisites::find_cast_failed(&super::cast_prerequisites::drain_frames(
            &send_rx
        ))
        .map(|r| r.0),
        Some(SpellCastResult::NotReady as i32),
        "sibling spell in active cooldown category must fail with NotReady"
    );

    // 2. Charge spell (max 2 charges): casts 1 and 2 succeed, cast 3 fails with NotReady!
    for id in [72, 73] {
        assert!(crate::player_cast::request(
            &mut session,
            super::cast_prerequisites::cast_request(
                player_guid,
                target_guid,
                charge_spell,
                id,
                None
            )
        ));
        s14::tick_cast(&mut session).await;
        assert!(super::cast_prerequisites::has_opcode(
            &super::cast_prerequisites::drain_frames(&send_rx),
            ServerOpcodes::SpellGo
        ));
    }
    assert!(crate::player_cast::request(
        &mut session,
        super::cast_prerequisites::cast_request(player_guid, target_guid, charge_spell, 74, None)
    ));
    s14::tick_cast(&mut session).await;
    assert_eq!(
        super::cast_prerequisites::find_cast_failed(&super::cast_prerequisites::drain_frames(
            &send_rx
        ))
        .map(|r| r.0),
        Some(SpellCastResult::NotReady as i32),
        "3rd cast after consuming 2/2 charges must fail with NotReady"
    );

    // 3. GCD-only spell (recovery_time_ms=0, cooldown_ms=1500) must NOT persist a spell cooldown row!
    assert!(crate::player_cast::request(
        &mut session,
        super::cast_prerequisites::cast_request(player_guid, target_guid, gcd_only_spell, 75, None)
    ));
    s14::tick_cast(&mut session).await;
    assert!(super::cast_prerequisites::has_opcode(
        &super::cast_prerequisites::drain_frames(&send_rx),
        ServerOpcodes::SpellGo
    ));
    let persisted_gcd = session
        .core
        .with_owned_player_like_cpp(|p| {
            p.unit()
                .subsystems()
                .spells
                .history
                .cooldown(gcd_only_spell as u32)
                .is_some()
        })
        .unwrap();
    assert!(
        !persisted_gcd,
        "GCD-only spell must not persist a per-spell cooldown row in SpellHistory"
    );
}
