//! Quest operations for the QA bot.
//!
//! Moved out of main.rs under #630. Behaviour is preserved.

use super::*;

pub(crate) fn parse_quest_objective_rows(value: &str) -> Result<Vec<QuestObjectiveDbRow>> {
    let mut rows = Vec::new();
    for raw in value.split(',') {
        let raw = raw.trim();
        if raw.is_empty() {
            continue;
        }
        let (objective, data) = raw
            .split_once(':')
            .or_else(|| raw.split_once('='))
            .ok_or_else(|| anyhow!("Quest objective row `{raw}` must use storage:data"))?;
        rows.push(QuestObjectiveDbRow {
            objective: objective
                .trim()
                .parse()
                .map_err(|e| anyhow!("Invalid objective storage index `{objective}`: {e}"))?,
            data: data
                .trim()
                .parse()
                .map_err(|e| anyhow!("Invalid objective data `{data}`: {e}"))?,
        });
    }
    if rows.is_empty() {
        bail!("Quest objective rows cannot be empty");
    }
    rows.sort();
    rows.dedup_by_key(|row| row.objective);
    Ok(rows)
}
pub(crate) fn quest_smoke_options_from_cli(cli: &CliOptions) -> Result<QuestSmokeOptions> {
    let creature_entry = cli.quest_creature_entry.ok_or_else(|| {
        anyhow!("--quest-smoke requires --quest-creature-entry or WOW_BOT_QUEST_CREATURE_ENTRY")
    })?;
    if (cli.quest_accept || cli.quest_turn_in || cli.quest_reset) && cli.quest_expected_id.is_none()
    {
        bail!("--quest-accept/--quest-turn-in/--quest-reset require --expect-quest or WOW_BOT_QUEST_EXPECT_ID");
    }
    if cli.quest_expect_level_up && !cli.quest_turn_in {
        bail!("--quest-expect-level-up requires --quest-turn-in");
    }
    if cli.quest_objective_persist {
        if cli.quest_expected_id.is_none() {
            bail!("--quest-objective-persist requires --expect-quest or WOW_BOT_QUEST_EXPECT_ID");
        }
        if cli.quest_objectives.is_empty() {
            bail!("--quest-objective-persist requires --quest-objectives storage:data");
        }
    }
    if let Some(level) = cli.quest_set_level {
        if !(1..=80).contains(&level) {
            bail!("--quest-set-level must be in the 1..=80 player level range");
        }
    }
    if matches!(cli.quest_set_race, Some(0)) {
        bail!("--quest-set-race must be nonzero");
    }
    if matches!(cli.quest_set_class, Some(0)) {
        bail!("--quest-set-class must be nonzero");
    }

    Ok(QuestSmokeOptions {
        creature_entry,
        creature_spawn_guid: cli.quest_creature_guid,
        creature_guid_counter: cli.quest_guid_counter,
        map_id: cli.quest_map_id,
        expected_quest_id: cli.quest_expected_id,
        forbidden_quest_id: cli.quest_forbidden_id,
        forbidden_title_contains: cli.quest_forbidden_title.clone(),
        query_details: (cli.quest_query_details || cli.quest_accept) && !cli.quest_turn_in,
        accept: cli.quest_accept,
        turn_in: cli.quest_turn_in,
        expect_level_up: cli.quest_expect_level_up,
        reward_choice_item: cli.quest_reward_choice_item,
        reset_before_run: cli.quest_reset,
        relocate_before_login: cli.quest_relocate,
        set_level_before_login: cli.quest_set_level,
        set_xp_before_login: cli.quest_set_xp,
        set_race_before_login: cli.quest_set_race,
        set_class_before_login: cli.quest_set_class,
        objective_persist: cli.quest_objective_persist,
        objective_seed: cli.quest_objectives.clone(),
        objective_status: cli.quest_objective_status,
        gossip_select_option_id: cli.gossip_select_option_id,
        expect_trainer_list: cli.expect_trainer_list,
        expect_trainer_id: cli.expect_trainer_id,
        timeout_secs: cli.quest_timeout_secs,
    })
}
pub(crate) fn parse_time_sync_request_sequence(payload: &[u8]) -> Result<u32> {
    let bytes: [u8; 4] = payload
        .try_into()
        .map_err(|_| anyhow!("SMSG_TIME_SYNC_REQUEST payload must contain exactly 4 bytes"))?;
    Ok(u32::from_le_bytes(bytes))
}
#[allow(clippy::too_many_arguments)]
pub(crate) async fn run_quest_smoke(
    bot_index: usize,
    bot: &config::BotConfig,
    stream: &mut TcpStream,
    crypt: &mut WorldCrypt,
    server_inflater: &mut ServerPacketInflater,
    realm_connection: &mut Option<EncryptedWorldConnection>,
    quest_options: &QuestSmokeOptions,
    result: &mut BotRunResult,
) {
    match run_quest_smoke_inner(
        bot_index,
        bot,
        stream,
        crypt,
        server_inflater,
        realm_connection,
        quest_options,
        result,
    )
    .await
    {
        Ok(()) => {
            let pass = quest_smoke_passes(quest_options, result);
            result.quest_smoke_passed = Some(pass);
            if pass {
                info!(
                    "[Bot {}] ✅ Quest smoke passed: ids={:?} titles={:?}",
                    bot_index, result.quest_ids_seen, result.quest_titles_seen
                );
            } else if result.quest_failure.is_none() {
                result.quest_failure = Some("Quest response expectations were not met".to_string());
            }
        }
        Err(e) => {
            result.quest_smoke_passed = Some(false);
            result.quest_failure = Some(e.to_string());
            warn!("[Bot {}] Quest smoke failed: {}", bot_index, e);
        }
    }
}
pub(crate) fn sorted_quest_objective_rows(
    mut rows: Vec<QuestObjectiveDbRow>,
) -> Vec<QuestObjectiveDbRow> {
    rows.sort();
    rows
}
pub(crate) async fn logout_and_verify_quest_objectives(
    bot_index: usize,
    bot: &config::BotConfig,
    stream: &mut TcpStream,
    crypt: &mut WorldCrypt,
    server_inflater: &mut ServerPacketInflater,
    quest_options: &QuestSmokeOptions,
    result: &mut BotRunResult,
) -> Result<()> {
    let quest_id = quest_options
        .expected_quest_id
        .ok_or_else(|| anyhow!("Objective persistence requested without quest id"))?;

    send_encrypted_packet(stream, crypt, 0x34D6, &[0]).await?;
    info!("[Bot {}] ✅ CMSG_LOGOUT_REQUEST sent", bot_index);

    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while tokio::time::Instant::now() < deadline {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        match tokio::time::timeout(
            remaining,
            read_encrypted_packet(stream, crypt, server_inflater),
        )
        .await
        {
            Ok(Ok((op, payload))) => {
                result.seen_opcodes.push(format!("0x{:04X}", op));
                let parsed = parse_packet(op, &payload);
                info!("[Bot {}] 📦 {}", bot_index, parsed);
                if op == 0x2684 {
                    info!("[Bot {}] ✅ SMSG_LOGOUT_COMPLETE received", bot_index);
                    break;
                }
            }
            Ok(Err(e)) => {
                warn!("[Bot {}] Logout read error: {}", bot_index, e);
                break;
            }
            Err(_) => break,
        }
    }

    tokio::time::sleep(Duration::from_millis(500)).await;
    let bot_for_db = bot.clone();
    let after =
        tokio::task::spawn_blocking(move || load_bot_quest_objectives(&bot_for_db, quest_id))
            .await
            .map_err(|e| anyhow!("Quest objective after-load worker join failed: {}", e))??;
    let expected = sorted_quest_objective_rows(quest_options.objective_seed.clone());
    let actual = sorted_quest_objective_rows(after);
    result.quest_objective_db_after = actual.clone();
    result.quest_objective_db_verified = actual == expected;
    if !result.quest_objective_db_verified {
        bail!(
            "objective rows changed across logout: expected {:?}, got {:?}",
            expected,
            actual
        );
    }

    Ok(())
}
async fn read_quest_packet_from_either_socket(
    slice: Duration,
    stream: &mut TcpStream,
    crypt: &mut WorldCrypt,
    server_inflater: &mut ServerPacketInflater,
    realm_connection: &mut Option<EncryptedWorldConnection>,
) -> std::result::Result<Result<(bool, u16, Vec<u8>)>, tokio::time::error::Elapsed> {
    let Some(realm) = realm_connection.as_mut() else {
        return tokio::time::timeout(slice, read_encrypted_packet(stream, crypt, server_inflater))
            .await
            .map(|res| res.map(|(op, payload)| (true, op, payload)));
    };
    let mut instance_peek = [0u8; 1];
    let mut realm_peek = [0u8; 1];
    let ready = tokio::time::timeout(slice, async {
        tokio::select! {
            bytes = stream.peek(&mut instance_peek) => {
                if bytes? == 0 {
                    bail!("instance closed during quest smoke");
                }
                Ok::<bool, anyhow::Error>(true)
            }
            bytes = realm.stream.peek(&mut realm_peek) => {
                if bytes? == 0 {
                    bail!("realm closed during quest smoke");
                }
                Ok(false)
            }
        }
    })
    .await;
    let instance = match ready {
        Ok(Ok(instance)) => instance,
        Ok(Err(error)) => return Ok(Err(error)),
        Err(elapsed) => return Err(elapsed),
    };
    let packet = if instance {
        read_encrypted_packet(stream, crypt, server_inflater).await
    } else {
        read_encrypted_packet(&mut realm.stream, &mut realm.crypt, &mut realm.inflater).await
    };
    Ok(packet.map(|(op, payload)| (instance, op, payload)))
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn run_quest_smoke_inner(
    bot_index: usize,
    bot: &config::BotConfig,
    stream: &mut TcpStream,
    crypt: &mut WorldCrypt,
    server_inflater: &mut ServerPacketInflater,
    realm_connection: &mut Option<EncryptedWorldConnection>,
    quest_options: &QuestSmokeOptions,
    result: &mut BotRunResult,
) -> Result<()> {
    let options_for_db = quest_options.clone();
    let bot_for_db = bot.clone();
    let (mut target, match_radius) = tokio::task::spawn_blocking(move || {
        resolve_quest_target_for_bot(&bot_for_db, &options_for_db)
    })
    .await
    .map_err(|e| anyhow!("Quest target DB worker join failed: {}", e))??;
    discover_resolved_creature_target(
        stream,
        crypt,
        server_inflater,
        &mut target,
        match_radius,
        "questgiver discovery",
        result,
    )
    .await?;

    result.quest_target_entry = Some(target.entry);
    result.quest_target_spawn_guid = Some(target.spawn_guid);
    result.quest_target_guid_counter = Some(target.guid_counter);
    result.quest_target_map_id = Some(target.map_id);

    info!(
        "[Bot {}] Quest smoke target: entry={} spawn_guid={} guid_counter={} map={}",
        bot_index, target.entry, target.spawn_guid, target.guid_counter, target.map_id
    );

    send_encrypted_packet(stream, crypt, 0x349C, &target.packed_guid).await?;
    send_encrypted_packet(stream, crypt, 0x3492, &target.packed_guid).await?;
    result.quest_gossip_hello_sent = true;
    info!("[Bot {}] ✅ CMSG_GOSSIP_HELLO sent", bot_index);

    let expected_system = crate::chat_say::expected_system_list();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(quest_options.timeout_secs);
    let mut post_reward_settle_deadline: Option<tokio::time::Instant> = None;
    let mut questgiver_hello_sent = false;
    let mut details_query_sent_for: Option<u32> = None;
    let mut accept_sent_for: Option<u32> = None;

    if quest_options.turn_in {
        let quest_id = quest_options
            .expected_quest_id
            .ok_or_else(|| anyhow!("Quest turn-in requested without expected quest id"))?;
        let complete = build_quest_giver_complete_quest(&target.packed_guid, quest_id);
        send_encrypted_packet(stream, crypt, 0x3499, &complete).await?;
        result.quest_complete_sent = true;
        info!(
            "[Bot {}] ✅ CMSG_QUEST_GIVER_COMPLETE_QUEST sent for quest {}",
            bot_index, quest_id
        );
    }

    while tokio::time::Instant::now() < deadline {
        let now = tokio::time::Instant::now();
        let active_deadline = post_reward_settle_deadline
            .map(|d| d.min(deadline))
            .unwrap_or(deadline);
        if now >= active_deadline {
            break;
        }
        let remaining = active_deadline.saturating_duration_since(now);
        let slice = remaining.min(Duration::from_millis(500));
        match read_quest_packet_from_either_socket(
            slice,
            stream,
            crypt,
            server_inflater,
            realm_connection,
        )
        .await
        {
            Ok(Ok((_from_instance, op, payload))) => {
                result.seen_opcodes.push(format!("0x{:04X}", op));
                let parsed = parse_packet(op, &payload);
                info!("[Bot {}] 📦 {}", bot_index, parsed);
                if op == crate::chat_say::SMSG_CHAT {
                    crate::chat_say::record(&payload, result);
                } else if op == SMSG_TIME_SYNC_REQUEST {
                    if let Ok(sequence) = parse_time_sync_request_sequence(&payload) {
                        let response = build_time_sync_response_payload(sequence, 0);
                        send_encrypted_packet(stream, crypt, CMSG_TIME_SYNC_RESPONSE, &response)
                            .await?;
                    }
                }
                record_quest_objective_login_signal(op, &payload, quest_options, result);
                handle_quest_smoke_packet(op, &payload, result);

                if let Some(gossip_option_id) = quest_options.gossip_select_option_id {
                    if !result.quest_gossip_select_sent {
                        if let Some(gossip_id) = result.quest_gossip_id_seen {
                            let select = build_gossip_select_option(
                                &target.packed_guid,
                                gossip_id,
                                gossip_option_id,
                            );
                            send_encrypted_packet(stream, crypt, 0x3494, &select).await?;
                            result.quest_gossip_select_sent = true;
                            info!(
                                "[Bot {}] ✅ CMSG_GOSSIP_SELECT_OPTION sent: gossip_id={} option_id={}",
                                bot_index, gossip_id, gossip_option_id
                            );
                        }
                    }
                }

                if quest_options.query_details
                    && details_query_sent_for.is_none()
                    && !quest_details_or_request_items_seen(result)
                {
                    if let Some(quest_id) = select_quest_to_query(quest_options, result) {
                        let query = build_quest_giver_query_quest(&target.packed_guid, quest_id);
                        send_encrypted_packet(stream, crypt, 0x3497, &query).await?;
                        details_query_sent_for = Some(quest_id);
                        info!(
                            "[Bot {}] ✅ CMSG_QUEST_GIVER_QUERY_QUEST sent for quest {}",
                            bot_index, quest_id
                        );
                    }
                }

                if quest_options.accept && result.quest_details_seen && accept_sent_for.is_none() {
                    if let Some(quest_id) = select_quest_to_query(quest_options, result) {
                        let accept = build_quest_giver_accept_quest(&target.packed_guid, quest_id);
                        send_encrypted_packet(stream, crypt, 0x3498, &accept).await?;
                        result.quest_accept_sent = true;
                        accept_sent_for = Some(quest_id);
                        info!(
                            "[Bot {}] ✅ CMSG_QUEST_GIVER_ACCEPT_QUEST sent for quest {}",
                            bot_index, quest_id
                        );
                    }
                }

                if quest_options.turn_in
                    && result.quest_offer_reward_seen
                    && !result.quest_choose_reward_sent
                {
                    if let Some(quest_id) = quest_options.expected_quest_id {
                        let qty = if quest_options.reward_choice_item != 0 {
                            1
                        } else {
                            0
                        };
                        let choose = build_quest_giver_choose_reward(
                            &target.packed_guid,
                            quest_id,
                            quest_options.reward_choice_item,
                            qty,
                        );
                        send_encrypted_packet(stream, crypt, 0x349A, &choose).await?;
                        result.quest_choose_reward_sent = true;
                        info!(
                            "[Bot {}] ✅ CMSG_QUEST_GIVER_CHOOSE_REWARD sent for quest {} choice_item={}",
                            bot_index, quest_id, quest_options.reward_choice_item
                        );
                    }
                }

                if quest_options.turn_in
                    && result.quest_reward_complete_seen
                    && post_reward_settle_deadline.is_none()
                {
                    // Allow a short window for realm-socket module SMSG_CHAT and SMSG_LEVEL_UP_INFO.
                    post_reward_settle_deadline =
                        Some(tokio::time::Instant::now() + Duration::from_secs(3));
                }

                if quest_smoke_has_enough_signal(quest_options, &expected_system, result) {
                    break;
                }
            }
            Ok(Err(e)) => {
                warn!("[Bot {}] Quest smoke read error: {}", bot_index, e);
                break;
            }
            Err(_) => {
                if !questgiver_hello_sent && !quest_options.turn_in {
                    send_encrypted_packet(stream, crypt, 0x3496, &target.packed_guid).await?;
                    result.quest_questgiver_hello_sent = true;
                    questgiver_hello_sent = true;
                    info!("[Bot {}] ✅ CMSG_QUEST_GIVER_HELLO sent", bot_index);
                }
            }
        }
    }

    if !quest_options.objective_persist
        && !quest_options.turn_in
        && !result.quest_gossip_message_seen
        && !result.quest_quest_list_seen
        && !result.quest_details_seen
        && !result.quest_request_items_seen
        && !result.trainer_list_seen
    {
        bail!("No GossipMessage, QuestList, QuestDetails, RequestItems, or TrainerList response received");
    }

    if quest_options.accept {
        let quest_id = quest_options
            .expected_quest_id
            .or(accept_sent_for)
            .ok_or_else(|| {
                anyhow!("Quest accept requested but no selected quest id was available")
            })?;
        let bot_for_db = bot.clone();
        let (verified, status) =
            tokio::task::spawn_blocking(move || verify_quest_accepted_in_db(&bot_for_db, quest_id))
                .await
                .map_err(|e| anyhow!("Quest DB verification worker join failed: {}", e))??;
        result.quest_db_verified = verified;
        result.quest_db_status = status;
    }

    if quest_options.turn_in {
        let quest_id = quest_options
            .expected_quest_id
            .ok_or_else(|| anyhow!("Quest turn-in requested without expected quest id"))?;
        let bot_for_db = bot.clone();
        let (rewarded, db_level) =
            tokio::task::spawn_blocking(move || verify_quest_rewarded_in_db(&bot_for_db, quest_id))
                .await
                .map_err(|e| {
                    anyhow!("Quest rewarded DB verification worker join failed: {}", e)
                })??;
        result.quest_rewarded_db_verified = rewarded;
        result.quest_db_level_after = db_level;
    }

    if !expected_system.is_empty() {
        result.chat_say = Some(crate::chat_say::judge(
            Vec::new(),
            Vec::new(),
            expected_system,
            result,
        ));
    }

    Ok(())
}
pub(crate) fn record_quest_offers(
    offers: Vec<packet_parser::QuestOffer>,
    result: &mut BotRunResult,
) {
    for offer in offers {
        record_quest_id(offer.quest_id, result);
        if !offer.title.is_empty() && !result.quest_titles_seen.contains(&offer.title) {
            result.quest_titles_seen.push(offer.title);
        }
    }
}
pub(crate) fn record_quest_id(quest_id: u32, result: &mut BotRunResult) {
    if quest_id != 0 && !result.quest_ids_seen.contains(&quest_id) {
        result.quest_ids_seen.push(quest_id);
    }
}
pub(crate) fn select_quest_to_query(
    quest_options: &QuestSmokeOptions,
    result: &BotRunResult,
) -> Option<u32> {
    if let Some(expected) = quest_options.expected_quest_id {
        if result.quest_ids_seen.contains(&expected) {
            return Some(expected);
        }
    }
    result.quest_ids_seen.first().copied()
}
pub(crate) fn quest_smoke_has_enough_signal(
    quest_options: &QuestSmokeOptions,
    expected_system: &[String],
    result: &BotRunResult,
) -> bool {
    if quest_options.expect_trainer_list {
        return result.trainer_list_seen;
    }
    if quest_options.turn_in {
        let system_ok = expected_system.iter().all(|needle| {
            result
                .chat_received
                .iter()
                .any(|chat| chat.msg_type == CHAT_MSG_SYSTEM && chat.text.contains(needle.as_str()))
        });
        let level_ok = !quest_options.expect_level_up || result.quest_level_up_seen.is_some();
        return result.quest_choose_reward_sent
            && result.quest_reward_complete_seen
            && system_ok
            && level_ok;
    }
    if quest_options.accept {
        return result.quest_accept_sent
            && (result.quest_accept_confirm_seen || result.quest_db_verified);
    }
    if quest_options.query_details {
        quest_details_or_request_items_seen(result)
    } else {
        result.quest_gossip_message_seen
            || result.quest_quest_list_seen
            || result.quest_details_seen
            || result.quest_request_items_seen
    }
}
pub(crate) fn quest_smoke_passes(
    quest_options: &QuestSmokeOptions,
    result: &mut BotRunResult,
) -> bool {
    result.quest_failure = None;

    if !quest_options.objective_persist
        && !quest_options.turn_in
        && !result.quest_gossip_message_seen
        && !result.quest_quest_list_seen
        && !result.quest_details_seen
        && !result.quest_request_items_seen
        && !result.trainer_list_seen
    {
        result.quest_failure = Some("No questgiver or trainer response was received".to_string());
        return false;
    }

    if quest_options.expect_trainer_list && !result.trainer_list_seen {
        result.quest_failure = Some("TrainerList was not received".to_string());
        return false;
    }

    if let Some(expected) = quest_options.expect_trainer_id {
        if result.trainer_id_seen != Some(expected) {
            result.quest_failure = Some(format!(
                "Expected trainer id {}, got {:?}",
                expected, result.trainer_id_seen
            ));
            return false;
        }
    }

    if quest_options.query_details
        && !quest_options.objective_persist
        && !quest_details_or_request_items_seen(result)
    {
        result.quest_failure = Some("QuestDetails or RequestItems was not received".to_string());
        return false;
    }

    if quest_options.accept {
        if !result.quest_accept_sent {
            result.quest_failure = Some("Quest accept packet was not sent".to_string());
            return false;
        }
        if !result.quest_db_verified {
            result.quest_failure = Some(format!(
                "Accepted quest was not verified in DB (status={:?})",
                result.quest_db_status
            ));
            return false;
        }
    }

    if quest_options.turn_in {
        if !result.quest_complete_sent {
            result.quest_failure = Some("Quest complete packet was not sent".to_string());
            return false;
        }
        if !result.quest_offer_reward_seen {
            result.quest_failure =
                Some("SMSG_QUEST_GIVER_OFFER_REWARD_MESSAGE was not received".to_string());
            return false;
        }
        if !result.quest_choose_reward_sent {
            result.quest_failure = Some("Quest choose-reward packet was not sent".to_string());
            return false;
        }
        if !result.quest_reward_complete_seen {
            result.quest_failure =
                Some("SMSG_QUEST_GIVER_QUEST_COMPLETE was not received".to_string());
            return false;
        }
        if !result.quest_rewarded_db_verified {
            result.quest_failure = Some(
                "Rewarded quest was not verified in character_queststatus_rewarded".to_string(),
            );
            return false;
        }
        if quest_options.expect_level_up {
            let expected_min = quest_options
                .set_level_before_login
                .or_else(|| result.quest_character_before.map(|s| s.level))
                .map(|lvl| lvl.saturating_add(1));
            let leveled_by_packet = match (result.quest_level_up_seen, expected_min) {
                (Some(seen), Some(min)) => seen >= min,
                (Some(_), None) => true,
                (None, _) => false,
            };
            let leveled_by_db = match (result.quest_db_level_after, expected_min) {
                (Some(after), Some(min)) => after >= min,
                _ => false,
            };
            if !leveled_by_packet || !leveled_by_db {
                result.quest_failure = Some(format!(
                    "Expected level-up >= {:?}, got packet={:?} db={:?}",
                    expected_min, result.quest_level_up_seen, result.quest_db_level_after
                ));
                return false;
            }
        }
    }

    if let Some(chat_evidence) = &result.chat_say {
        if !chat_evidence.passed {
            result.quest_failure = Some(format!(
                "Expected system chat messages missing: {:?}",
                chat_evidence.missing_system
            ));
            return false;
        }
    }

    if quest_options.objective_persist && !result.quest_objective_db_verified {
        result.quest_failure = Some(format!(
            "Quest objective DB rows did not survive logout (before={:?}, after={:?})",
            result.quest_objective_db_before, result.quest_objective_db_after
        ));
        return false;
    }

    if !quest_options.objective_persist {
        if let Some(expected) = quest_options.expected_quest_id {
            if !result.quest_ids_seen.contains(&expected) {
                result.quest_failure = Some(format!("Expected quest {} was not seen", expected));
                return false;
            }
        }
    }

    if let Some(forbidden) = quest_options.forbidden_quest_id {
        if result.quest_ids_seen.contains(&forbidden) {
            result.quest_failure = Some(format!("Forbidden quest {} was offered", forbidden));
            return false;
        }
    }

    if let Some(forbidden_title) = &quest_options.forbidden_title_contains {
        let needle = forbidden_title.to_ascii_lowercase();
        if result
            .quest_titles_seen
            .iter()
            .any(|title| title.to_ascii_lowercase().contains(&needle))
        {
            result.quest_failure = Some(format!(
                "Forbidden quest title fragment `{}` was offered",
                forbidden_title
            ));
            return false;
        }
    }

    true
}
/// Resolve the questgiver's SQL spawn. Without an explicit live counter the
/// returned target has `guid_counter == 0` and the post-login phase discovers
/// its ObjectGuid near the SQL position; the f32 is that match radius.
pub(crate) fn resolve_quest_target_for_bot(
    bot: &config::BotConfig,
    quest_options: &QuestSmokeOptions,
) -> Result<(ResolvedCreatureTarget, f32)> {
    use mysql::prelude::Queryable;

    let world_url = world_db_url()?;
    let world_opts =
        mysql::Opts::from_url(&world_url).map_err(|e| anyhow!("Bad world DB URL: {}", e))?;
    let mut world =
        mysql::Conn::new(world_opts).map_err(|e| anyhow!("Connect to world DB failed: {}", e))?;

    let (spawn_guid, entry, map_id, x, y, z, orientation, wander_distance) = if let Some(
        spawn_guid,
    ) =
        quest_options.creature_spawn_guid
    {
        let row: Option<(u64, u32, u32, f64, f64, f64, f32, f32)> = world
            .exec_first(
                "SELECT guid, id, map, position_x, position_y, position_z, orientation, wander_distance \
                 FROM creature WHERE guid = ?",
                (spawn_guid,),
            )
            .map_err(|e| anyhow!("Lookup creature spawn {}: {}", spawn_guid, e))?;
        let (guid, entry, map_id, x, y, z, orientation, wander_distance) =
            row.ok_or_else(|| anyhow!("No world.creature row for guid {}", spawn_guid))?;
        if entry != quest_options.creature_entry {
            bail!(
                "Creature guid {} has entry {}, expected {}",
                guid,
                entry,
                quest_options.creature_entry
            );
        }
        (
            guid,
            entry,
            quest_options.map_id.unwrap_or(map_id as u16),
            x,
            y,
            z,
            orientation,
            wander_distance,
        )
    } else {
        let player_position = load_bot_position(bot.character_guid).ok();
        let map_id = quest_options
            .map_id
            .or_else(|| player_position.as_ref().map(|p| p.0))
            .ok_or_else(|| {
                anyhow!("Set WOW_BOT_QUEST_MAP_ID or use a bot character with a saved map position")
            })?;

        let row: Option<(u64, u32, u32, f64, f64, f64, f32, f32)> = if let Some((
            player_map,
            x,
            y,
            z,
        )) = player_position
        {
            let query_map = if quest_options.map_id.is_some() {
                map_id
            } else {
                player_map
            };
            world
                .exec_first(
                    "SELECT guid, id, map, position_x, position_y, position_z, orientation, wander_distance FROM creature \
                     WHERE id = ? AND map = ? \
                     ORDER BY POW(position_x - ?, 2) + POW(position_y - ?, 2) + POW(position_z - ?, 2) \
                     LIMIT 1",
                    (quest_options.creature_entry, query_map, x, y, z),
                )
                .map_err(|e| anyhow!("Lookup nearest creature target: {}", e))?
        } else {
            world
                .exec_first(
                    "SELECT guid, id, map, position_x, position_y, position_z, orientation, wander_distance FROM creature \
                     WHERE id = ? AND map = ? \
                     ORDER BY guid LIMIT 1",
                    (quest_options.creature_entry, map_id),
                )
                .map_err(|e| anyhow!("Lookup creature target by entry/map: {}", e))?
        };

        row.ok_or_else(|| {
            anyhow!(
                "No world.creature row for entry {} on map {}",
                quest_options.creature_entry,
                map_id
            )
        })
        .map(
            |(guid, entry, row_map, x, y, z, orientation, wander_distance)| {
                (
                    guid,
                    entry,
                    row_map as u16,
                    x,
                    y,
                    z,
                    orientation,
                    wander_distance,
                )
            },
        )?
    };

    let target = quest_target_from_spawn(
        quest_options.creature_guid_counter,
        (spawn_guid, entry, map_id),
        (x, y, z, orientation),
    );
    let radius = if target.guid_counter == 0 {
        discovery_match_radius_for_spawn(&mut world, "questgiver", &target, wander_distance)?
    } else {
        wander_distance.max(0.0) + 2.0
    };
    Ok((target, radius))
}
/// Counter 0 means "discover after login"; an explicit counter keeps the
/// pre-built packed GUID (WOW_BOT_QUEST_RUNTIME_COUNTER override).
pub(crate) fn quest_target_from_spawn(
    runtime_counter: Option<u64>,
    (spawn_guid, entry, map_id): (u64, u32, u16),
    (x, y, z, orientation): (f64, f64, f64, f32),
) -> ResolvedCreatureTarget {
    let guid_counter = runtime_counter.unwrap_or(0);
    let packed_guid = runtime_counter
        .map(|counter| {
            let (low, high) = create_creature_guid_raw(map_id, entry, counter);
            build_packed_guid(low, high)
        })
        .unwrap_or_default();
    ResolvedCreatureTarget {
        entry,
        spawn_guid,
        guid_counter,
        map_id,
        x,
        y,
        z,
        orientation,
        packed_guid,
    }
}
pub(crate) fn reset_bot_quest_state(
    conn: &mut mysql::Conn,
    character_guid: u64,
    quest_id: u32,
) -> Result<()> {
    use mysql::prelude::Queryable;

    conn.exec_drop(
        "DELETE FROM character_queststatus WHERE guid = ? AND quest = ?",
        (character_guid, quest_id),
    )
    .map_err(|e| anyhow!("DELETE character_queststatus: {}", e))?;
    conn.exec_drop(
        "DELETE FROM character_queststatus_objectives WHERE guid = ? AND quest = ?",
        (character_guid, quest_id),
    )
    .map_err(|e| anyhow!("DELETE character_queststatus_objectives: {}", e))?;
    conn.exec_drop(
        "DELETE FROM character_queststatus_rewarded WHERE guid = ? AND quest = ?",
        (character_guid, quest_id),
    )
    .map_err(|e| anyhow!("DELETE character_queststatus_rewarded: {}", e))?;
    Ok(())
}
pub(crate) fn seed_bot_quest_objective_state(
    conn: &mut mysql::Conn,
    character_guid: u64,
    quest_id: u32,
    status: u8,
    rows: &[QuestObjectiveDbRow],
) -> Result<()> {
    use mysql::prelude::Queryable;

    let accept_time = chrono::Utc::now().timestamp();
    conn.exec_drop(
        "REPLACE INTO character_queststatus \
         (guid, quest, status, explored, acceptTime, endTime) VALUES (?, ?, ?, 0, ?, 0)",
        (character_guid, quest_id, status, accept_time),
    )
    .map_err(|e| anyhow!("REPLACE character_queststatus: {}", e))?;
    conn.exec_drop(
        "DELETE FROM character_queststatus_objectives WHERE guid = ? AND quest = ?",
        (character_guid, quest_id),
    )
    .map_err(|e| anyhow!("DELETE character_queststatus_objectives: {}", e))?;

    for row in rows.iter().filter(|row| row.data != 0) {
        conn.exec_drop(
            "REPLACE INTO character_queststatus_objectives \
             (guid, quest, objective, data) VALUES (?, ?, ?, ?)",
            (character_guid, quest_id, row.objective, row.data),
        )
        .map_err(|e| anyhow!("REPLACE character_queststatus_objectives: {}", e))?;
    }
    Ok(())
}
pub(crate) fn load_bot_quest_objectives(
    bot: &config::BotConfig,
    quest_id: u32,
) -> Result<Vec<QuestObjectiveDbRow>> {
    use mysql::prelude::Queryable;

    let characters_url = characters_db_url()?;
    let opts = mysql::Opts::from_url(&characters_url)
        .map_err(|e| anyhow!("Bad characters DB URL: {}", e))?;
    let mut conn =
        mysql::Conn::new(opts).map_err(|e| anyhow!("Connect to characters DB failed: {}", e))?;
    let mut rows: Vec<QuestObjectiveDbRow> = conn
        .exec_map(
            "SELECT objective, data FROM character_queststatus_objectives \
             WHERE guid = ? AND quest = ? ORDER BY objective",
            (bot.character_guid, quest_id),
            |(objective, data)| QuestObjectiveDbRow { objective, data },
        )
        .map_err(|e| anyhow!("SELECT character_queststatus_objectives: {}", e))?;
    rows.sort();
    Ok(rows)
}
pub(crate) fn verify_quest_accepted_in_db(
    bot: &config::BotConfig,
    quest_id: u32,
) -> Result<(bool, Option<u8>)> {
    use mysql::prelude::Queryable;

    let characters_url = characters_db_url()?;
    let opts = mysql::Opts::from_url(&characters_url)
        .map_err(|e| anyhow!("Bad characters DB URL: {}", e))?;
    let mut conn =
        mysql::Conn::new(opts).map_err(|e| anyhow!("Connect to characters DB failed: {}", e))?;

    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    let mut last_status = None;
    loop {
        let row: Option<(u8,)> = conn
            .exec_first(
                "SELECT status FROM character_queststatus WHERE guid = ? AND quest = ?",
                (bot.character_guid, quest_id),
            )
            .map_err(|e| anyhow!("SELECT accepted quest status: {}", e))?;
        if let Some((status,)) = row {
            last_status = Some(status);
            if status != 0 {
                return Ok((true, last_status));
            }
        }

        if std::time::Instant::now() >= deadline {
            return Ok((false, last_status));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}
pub(crate) fn verify_quest_rewarded_in_db(
    bot: &config::BotConfig,
    quest_id: u32,
) -> Result<(bool, Option<u8>)> {
    use mysql::prelude::Queryable;

    let characters_url = characters_db_url()?;
    let opts = mysql::Opts::from_url(&characters_url)
        .map_err(|e| anyhow!("Bad characters DB URL: {}", e))?;
    let mut conn =
        mysql::Conn::new(opts).map_err(|e| anyhow!("Connect to characters DB failed: {}", e))?;

    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    loop {
        let rewarded: Option<(u32,)> = conn
            .exec_first(
                "SELECT quest FROM character_queststatus_rewarded WHERE guid = ? AND quest = ?",
                (bot.character_guid, quest_id),
            )
            .map_err(|e| anyhow!("SELECT rewarded quest status: {}", e))?;
        let level_row: Option<(u8,)> = conn
            .exec_first(
                "SELECT level FROM characters WHERE guid = ?",
                (bot.character_guid,),
            )
            .map_err(|e| anyhow!("SELECT character level after turn-in: {}", e))?;
        let last_level = level_row.map(|(level,)| level);
        if rewarded.is_some() {
            return Ok((true, last_level));
        }

        if std::time::Instant::now() >= deadline {
            return Ok((false, last_level));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}
pub(crate) fn build_quest_giver_query_quest(packed_guid: &[u8], quest_id: u32) -> Vec<u8> {
    let mut data = Vec::with_capacity(packed_guid.len() + 5);
    data.extend_from_slice(packed_guid);
    data.extend_from_slice(&quest_id.to_le_bytes());
    data.push(0x80); // RespondToGiver=true, MSB-first WriteBit/ReadBit.
    data
}
pub(crate) fn build_quest_giver_accept_quest(packed_guid: &[u8], quest_id: u32) -> Vec<u8> {
    let mut data = Vec::with_capacity(packed_guid.len() + 5);
    data.extend_from_slice(packed_guid);
    data.extend_from_slice(&quest_id.to_le_bytes());
    data.push(0x00); // StartCheat=false, padded to one bit byte.
    data
}
/// `CMSG_QUEST_GIVER_COMPLETE_QUEST` (`0x3499`):
/// `PackedGuid QuestGiverGUID`, `uint32 QuestID`, `1 bit FromScript`.
pub(crate) fn build_quest_giver_complete_quest(packed_guid: &[u8], quest_id: u32) -> Vec<u8> {
    let mut data = Vec::with_capacity(packed_guid.len() + 5);
    data.extend_from_slice(packed_guid);
    data.extend_from_slice(&quest_id.to_le_bytes());
    data.push(0x00); // FromScript=false
    data
}
/// `CMSG_QUEST_GIVER_CHOOSE_REWARD` (`0x349A`):
/// `PackedGuid QuestGiverGUID`, `uint32 QuestID`, `QuestChoiceItem`
/// (2 bits `LootItemType` = 0, `ItemInstance`, `int32 Quantity`).
pub(crate) fn build_quest_giver_choose_reward(
    packed_guid: &[u8],
    quest_id: u32,
    choice_item_id: u32,
    choice_quantity: i32,
) -> Vec<u8> {
    let mut data = Vec::with_capacity(packed_guid.len() + 4 + 1 + 12 + 2 + 4);
    data.extend_from_slice(packed_guid);
    data.extend_from_slice(&quest_id.to_le_bytes());
    data.push(0x00); // LootItemType = 0 (2 bits, byte-aligned before ItemInstance)
    data.extend_from_slice(&(choice_item_id as i32).to_le_bytes()); // ItemID
    data.extend_from_slice(&0i32.to_le_bytes()); // RandomPropertiesSeed
    data.extend_from_slice(&0i32.to_le_bytes()); // RandomPropertiesID
    data.push(0x00); // HasItemBonus = false (1 bit + flush)
    data.push(0x00); // ItemModCount = 0 (6 bits + flush)
    data.extend_from_slice(&choice_quantity.to_le_bytes()); // Quantity
    data
}

#[cfg(test)]
mod turn_in_tests {
    use super::*;

    #[test]
    fn quest_turn_in_packet_builders_and_parsers_match_wire_layout() {
        let packed_guid = vec![0x01, 0x01, 0x42, 0x20];
        let complete = build_quest_giver_complete_quest(&packed_guid, 783);
        assert_eq!(&complete[0..4], packed_guid.as_slice());
        assert_eq!(u32::from_le_bytes(complete[4..8].try_into().unwrap()), 783);
        assert_eq!(complete[8], 0x00);

        let choose = build_quest_giver_choose_reward(&packed_guid, 783, 0, 0);
        assert_eq!(choose.len(), packed_guid.len() + 4 + 1 + 12 + 2 + 4);
        assert_eq!(u32::from_le_bytes(choose[4..8].try_into().unwrap()), 783);
        assert_eq!(choose[8], 0x00); // LootItemType

        // SMSG_QUEST_GIVER_OFFER_REWARD_MESSAGE (0x2A94)
        let mut offer = packed_guid.clone();
        offer.extend_from_slice(&197i32.to_le_bytes());
        offer.extend_from_slice(&783u32.to_le_bytes());
        assert_eq!(
            packet_parser::parse_quest_offer_reward_summary(&offer),
            Some(packet_parser::QuestOfferRewardSummary { quest_id: 783 })
        );

        // SMSG_QUEST_GIVER_QUEST_COMPLETE (0x2A83)
        let mut complete_pkt = Vec::new();
        complete_pkt.extend_from_slice(&783u32.to_le_bytes());
        complete_pkt.extend_from_slice(&40u32.to_le_bytes());
        complete_pkt.extend_from_slice(&0i64.to_le_bytes());
        assert_eq!(
            packet_parser::parse_quest_complete_summary(&complete_pkt),
            Some(packet_parser::QuestCompleteSummary {
                quest_id: 783,
                xp: 40,
                money: 0,
            })
        );

        // SMSG_LEVEL_UP_INFO (0x26E9)
        let level_up = 2i32.to_le_bytes();
        assert_eq!(
            packet_parser::parse_level_up_info_summary(&level_up),
            Some(packet_parser::LevelUpInfoSummary { level: 2 })
        );
    }

    #[test]
    fn quest_turn_in_verdict_checks_reward_level_up_and_system_chat() {
        let options = QuestSmokeOptions {
            creature_entry: 197,
            creature_spawn_guid: None,
            creature_guid_counter: None,
            map_id: Some(0),
            expected_quest_id: Some(783),
            forbidden_quest_id: None,
            forbidden_title_contains: None,
            query_details: false,
            accept: false,
            turn_in: true,
            expect_level_up: true,
            reward_choice_item: 0,
            reset_before_run: false,
            relocate_before_login: true,
            set_level_before_login: Some(1),
            set_xp_before_login: Some(399),
            set_race_before_login: None,
            set_class_before_login: None,
            objective_persist: false,
            objective_seed: Vec::new(),
            objective_status: 1,
            gossip_select_option_id: None,
            expect_trainer_list: false,
            expect_trainer_id: None,
            timeout_secs: 15,
        };
        let mut result = BotRunResult {
            quest_complete_sent: true,
            quest_offer_reward_seen: true,
            quest_choose_reward_sent: true,
            quest_reward_complete_seen: true,
            quest_rewarded_db_verified: true,
            quest_level_up_seen: Some(2),
            quest_db_level_after: Some(2),
            quest_ids_seen: vec![783],
            chat_received: vec![
                crate::chat_say::ChatSeen {
                    msg_type: CHAT_MSG_SYSTEM,
                    sender_guid_low: 0,
                    sender: String::new(),
                    text: "Quest 783 done: 1 this session.".into(),
                },
                crate::chat_say::ChatSeen {
                    msg_type: CHAT_MSG_SYSTEM,
                    sender_guid_low: 0,
                    sender: String::new(),
                    text: "Milestone reached: level 2!".into(),
                },
            ],
            ..Default::default()
        };
        let expected = vec![
            "Quest 783 done: 1 this session.".to_string(),
            "Milestone reached: level 2!".to_string(),
        ];
        assert!(quest_smoke_has_enough_signal(&options, &expected, &result));
        result.chat_say = Some(crate::chat_say::judge(vec![], vec![], expected, &result));
        assert!(quest_smoke_passes(&options, &mut result));

        // Missing a required system chat message fails the verdict.
        result.chat_say = Some(crate::chat_say::judge(
            vec![],
            vec![],
            vec!["Milestone reached: level 99!".into()],
            &result,
        ));
        assert!(!quest_smoke_passes(&options, &mut result));
    }
}
