use super::*;

pub(super) struct PostLoginContext {
    pub(super) bot: config::BotConfig,
    pub(super) bot_index: usize,
    pub(super) dungeon_id: u32,
    pub(super) lfg_secs: u64,
    pub(super) auto_teleport: bool,
    pub(super) login_only: bool,
    pub(super) stand_state_options: Option<StandStateSmokeOptions>,
    pub(super) bank_options: Option<BankSmokeOptions>,
    pub(super) homebind_options: Option<HomebindSmokeOptions>,
    pub(super) inventory_swap_options: Option<InventorySwapSmokeOptions>,
    pub(super) vendor_options: Option<VendorSmokeOptions>,
    pub(super) rested_xp_options: Option<RestedXpSmokeOptions>,
    pub(super) loot_race_options: Option<loot_race::LootRaceOptions>,
    pub(super) group_capacity_options: Option<loot_race::GroupCapacityRaceOptions>,
    pub(super) equipment_set_options: Option<EquipmentSetSmokeOptions>,
    pub(super) quest_options: Option<QuestSmokeOptions>,
    pub(super) void_storage_options: Option<VoidStorageSmokeOptions>,
    pub(super) detour_chase_options: Option<DetourChaseCaptureOptions>,
    pub(super) creature_spell_options: Option<CreatureSpellCaptureOptions>,
    pub(super) post_login_smoke: Option<PostLoginSmokeOptions>,
    pub(super) acquisition_plan: Option<spell_acquisition::Plan>,
    pub(super) login_save_before: Option<login_save::Before>,
    pub(super) stream: TcpStream,
    pub(super) crypt: WorldCrypt,
    pub(super) server_inflater: ServerPacketInflater,
    pub(super) realm_connection: Option<EncryptedWorldConnection>,
    pub(super) cast_lifecycle_controller: Option<cast_lifecycle::Controller>,
    pub(super) saved_known_spells: Option<LoginKnownSpellsLikeCpp>,
    pub(super) loot_race_target_seen: bool,
    pub(super) vendor_target_seen: Option<DiscoveredCreatureGuid>,
    pub(super) void_storage_target_seen: Option<DiscoveredCreatureGuid>,
    pub(super) detour_chase_target_seen: Option<DiscoveredCreatureGuid>,
    pub(super) creature_spell_target_seen: Option<DiscoveredCreatureGuid>,
    pub(super) post_login_smoke_login: PostLoginSmokeLoginState,
    pub(super) result: BotRunResult,
}

pub(super) async fn run_post_login_and_lfg(ctx: PostLoginContext) -> Result<BotRunResult> {
    let PostLoginContext {
        bot,
        bot_index,
        dungeon_id,
        lfg_secs,
        auto_teleport,
        login_only,
        stand_state_options,
        bank_options,
        homebind_options,
        inventory_swap_options,
        vendor_options,
        rested_xp_options,
        loot_race_options,
        group_capacity_options,
        equipment_set_options,
        quest_options,
        mut void_storage_options,
        detour_chase_options,
        creature_spell_options,
        post_login_smoke,
        acquisition_plan,
        login_save_before,
        mut stream,
        mut crypt,
        mut server_inflater,
        mut realm_connection,
        cast_lifecycle_controller,
        saved_known_spells,
        loot_race_target_seen,
        vendor_target_seen,
        void_storage_target_seen,
        detour_chase_target_seen,
        creature_spell_target_seen,
        post_login_smoke_login,
        mut result,
    } = ctx;
    if let Some(cast_lifecycle_controller) = cast_lifecycle_controller {
        cast_lifecycle::run_after_login(
            cast_lifecycle_controller,
            &mut stream,
            &mut crypt,
            &mut server_inflater,
            &mut realm_connection,
            &mut result,
        )
        .await;
        return Ok(result);
    }

    if let Some(options) = post_login_smoke.as_ref() {
        run_post_login_smoke_phase(
            bot_index,
            &bot,
            &mut stream,
            &mut crypt,
            &mut server_inflater,
            &mut realm_connection,
            options,
            post_login_smoke_login,
            &mut result,
        )
        .await;
        return Ok(result);
    }

    if let Some(stand_state_options) = stand_state_options {
        run_stand_state_smoke(
            bot_index,
            &mut stream,
            &mut crypt,
            &mut server_inflater,
            &mut realm_connection,
            &stand_state_options,
            &mut result,
        )
        .await;
        return Ok(result);
    }

    if let Some(quest_options) = quest_options {
        run_quest_smoke(
            bot_index,
            &bot,
            &mut stream,
            &mut crypt,
            &mut server_inflater,
            &mut realm_connection,
            &quest_options,
            &mut result,
        )
        .await;
        if quest_options.objective_persist {
            if let Err(e) = logout_and_verify_quest_objectives(
                bot_index,
                &bot,
                &mut stream,
                &mut crypt,
                &mut server_inflater,
                &quest_options,
                &mut result,
            )
            .await
            {
                result.quest_failure = Some(format!("Quest objective persist QA failed: {e}"));
                result.quest_smoke_passed = Some(false);
            } else {
                result.quest_smoke_passed = Some(quest_smoke_passes(&quest_options, &mut result));
            }
        }
        if let Some(snapshot) = result.quest_character_before {
            restore_quest_character_after_run(
                bot_index,
                &bot,
                &mut stream,
                &mut crypt,
                &mut server_inflater,
                &mut realm_connection,
                &quest_options,
                snapshot,
                &mut result,
            )
            .await;
        }
        return Ok(result);
    }

    if let Some(bank_options) = bank_options {
        if let Err(error) = run_bank_smoke_phase(
            bot_index,
            &bot,
            &mut stream,
            &mut crypt,
            &mut server_inflater,
            &mut realm_connection,
            &bank_options,
            &mut result,
        )
        .await
        {
            result.bank_failure = Some(error.to_string());
            result.bank_smoke_passed = Some(false);
        }
        return Ok(result);
    }

    if let Some(mut void_storage_options) = void_storage_options.take() {
        if void_storage_options.discover_runtime_guid {
            let discovered = void_storage_target_seen.ok_or_else(|| {
            anyhow!(
                "void-storage vault keeper entry {} spawn {} was not discovered in login object updates",
                void_storage_options.vault_keeper.entry,
                void_storage_options.vault_keeper.spawn_guid
            )
        })?;
            void_storage_options.vault_keeper.guid_counter = discovered.low;
            void_storage_options.vault_keeper.packed_guid =
                build_packed_guid(discovered.low, discovered.high);
        }
        if let Err(error) = run_void_storage_smoke_phase(
            bot_index,
            &bot,
            &mut stream,
            &mut crypt,
            &mut server_inflater,
            &mut realm_connection,
            &void_storage_options,
            &mut result,
        )
        .await
        {
            result.void_storage_failure = Some(error.to_string());
            if result.void_storage_query_capture {
                result.void_storage_query_capture_passed = Some(false);
            } else {
                result.void_storage_smoke_passed = Some(false);
            }
        }
        return Ok(result);
    }

    if let Some(homebind_options) = homebind_options {
        if let Err(error) = run_homebind_smoke_phase(
            bot_index,
            &bot,
            &mut stream,
            &mut crypt,
            &mut server_inflater,
            &mut realm_connection,
            &homebind_options,
            &mut result,
        )
        .await
        {
            result.homebind_failure = Some(error.to_string());
            result.homebind_smoke_passed = Some(false);
        }
        return Ok(result);
    }

    if let Some(inventory_swap_options) = inventory_swap_options {
        if let Err(error) = run_inventory_swap_smoke_phase(
            bot_index,
            &bot,
            &mut stream,
            &mut crypt,
            &mut server_inflater,
            &mut realm_connection,
            &inventory_swap_options,
            &mut result,
        )
        .await
        {
            result.inventory_swap_failure = Some(error.to_string());
            result.inventory_swap_smoke_passed = Some(false);
        }
        return Ok(result);
    }

    if let Some(vendor_options) = vendor_options {
        if let Err(error) = run_vendor_smoke_phase(
            bot_index,
            &bot,
            &mut stream,
            &mut crypt,
            &mut server_inflater,
            &mut realm_connection,
            &vendor_options,
            vendor_target_seen,
            &mut result,
        )
        .await
        {
            let mut failure = error.to_string();
            if let Err(logout_error) = loot_race::logout_and_wait_routed_like_cpp(
                bot_index,
                &mut stream,
                &mut crypt,
                &mut server_inflater,
                realm_connection.as_mut(),
                bot.character_guid,
                &mut result,
            )
            .await
            {
                failure.push_str(&format!(
                    "; graceful logout after failure also failed: {logout_error}"
                ));
            }
            result.vendor_failure = Some(failure);
            result.vendor_smoke_passed = Some(false);
        }
        return Ok(result);
    }

    if let Some(rested_xp_options) = rested_xp_options {
        if let Err(error) = run_rested_xp_smoke_phase(
            bot_index,
            &bot,
            &mut stream,
            &mut crypt,
            &mut server_inflater,
            &mut realm_connection,
            &rested_xp_options,
            &mut result,
        )
        .await
        {
            result.rested_xp_failure = Some(error.to_string());
            result.rested_xp_smoke_passed = Some(false);
        }
        return Ok(result);
    }

    if let Some(detour_chase_options) = detour_chase_options {
        if let Err(error) = run_detour_chase_capture_phase(
            bot_index,
            &bot,
            &mut stream,
            &mut crypt,
            &mut server_inflater,
            &mut realm_connection,
            &detour_chase_options,
            detour_chase_target_seen,
            &mut result,
        )
        .await
        {
            result.detour_chase_failure = Some(error.to_string());
            result.detour_chase_capture_passed = Some(false);
            if !result.detour_chase_logout_confirmed {
                match loot_race::logout_and_wait_routed_like_cpp(
                    bot_index,
                    &mut stream,
                    &mut crypt,
                    &mut server_inflater,
                    realm_connection.as_mut(),
                    bot.character_guid,
                    &mut result,
                )
                .await
                {
                    Ok(_) => result.detour_chase_logout_confirmed = true,
                    Err(logout_error) => {
                        let failure = result.detour_chase_failure.get_or_insert_with(String::new);
                        failure.push_str(&format!(
                            "; graceful logout after failure also failed: {logout_error}"
                        ));
                    }
                }
            }
        }
        return Ok(result);
    }

    if let Some(creature_spell_options) = creature_spell_options {
        let capture_error = run_creature_spell_capture_phase(
            bot_index,
            &bot,
            &mut stream,
            &mut crypt,
            &mut server_inflater,
            &mut realm_connection,
            &creature_spell_options,
            creature_spell_target_seen,
            &mut result,
        )
        .await
        .err();

        let disconnect_result =
            disconnect_creature_spell_sockets(bot_index, &mut stream, &mut realm_connection).await;
        if disconnect_result.is_ok() {
            result.creature_spell_disconnect_confirmed = true;
        }

        match (capture_error, disconnect_result) {
            (None, Ok(())) => result.creature_spell_capture_passed = Some(true),
            (Some(error), Ok(())) => {
                result.creature_spell_failure = Some(error.to_string());
                result.creature_spell_capture_passed = Some(false);
            }
            (None, Err(disconnect_error)) => {
                result.creature_spell_failure = Some(format!(
                    "creature spell capture did not confirm both socket shutdowns: {disconnect_error}"
                ));
                result.creature_spell_capture_passed = Some(false);
            }
            (Some(error), Err(disconnect_error)) => {
                result.creature_spell_failure = Some(format!(
                    "{error}; best-effort socket disconnect after failure also failed: {disconnect_error}"
                ));
                result.creature_spell_capture_passed = Some(false);
            }
        }
        return Ok(result);
    }

    if let Some(loot_race_options) = loot_race_options {
        if let Err(error) = loot_race::run_phase(
            bot_index,
            &mut stream,
            &mut crypt,
            &mut server_inflater,
            &mut realm_connection,
            &loot_race_options,
            loot_race_target_seen,
            &mut result,
        )
        .await
        {
            result.loot_race_failure = Some(error.to_string());
            result.loot_race_smoke_passed = Some(false);
            loot_race::best_effort_close(
                bot_index,
                &mut stream,
                &mut crypt,
                &mut server_inflater,
                &mut realm_connection,
                loot_race_options.character_guid,
                &mut result,
            )
            .await;
        }
        return Ok(result);
    }

    if let Some(group_capacity_options) = group_capacity_options {
        if let Err(error) = loot_race::run_group_capacity_phase(
            bot_index,
            &mut stream,
            &mut crypt,
            &mut server_inflater,
            &mut realm_connection,
            &group_capacity_options,
            &mut result,
        )
        .await
        {
            result.group_capacity_failure = Some(error.to_string());
            result.group_capacity_race_smoke_passed = Some(false);
            loot_race::best_effort_logout_preserving_group(
                bot_index,
                &mut stream,
                &mut crypt,
                &mut server_inflater,
                &mut realm_connection,
                group_capacity_options.character_guid,
                &mut result,
            )
            .await;
        }
        return Ok(result);
    }

    if let Some(equipment_set_options) = equipment_set_options {
        if let Err(error) = run_equipment_set_smoke_phase(
            bot_index,
            &bot,
            &mut stream,
            &mut crypt,
            &mut server_inflater,
            realm_connection.as_mut(),
            &equipment_set_options,
            &mut result,
        )
        .await
        {
            result.equipment_set_failure = Some(error.to_string());
            result.equipment_set_smoke_passed = Some(false);
        }
        return Ok(result);
    }

    if login_only {
        login_save::finish_login(
            acquisition_plan.as_ref(),
            bot_index,
            &bot,
            login_save_before,
            saved_known_spells,
            &mut stream,
            &mut crypt,
            &mut server_inflater,
            &mut realm_connection,
            &mut result,
        )
        .await?;
        info!(
            "[Bot {}] ✅ Login-only smoke passed: world_auth=true enum_characters=true player_login=true",
            bot_index
        );
        return Ok(result);
    }

    // ── Step 8: LFG Setup ───────────────────────────────────────────────────
    // Opcodes verified against src/server/game/Server/Protocol/Opcodes.h:
    //   CMSG_DF_SET_ROLES = 0x3617    (was incorrectly 0x35EE)
    //   CMSG_DF_JOIN      = 0x360B
    //   CMSG_DF_READY_CHECK_RESPONSE = 0x361C  (was 0x360D)
    //   SMSG_LFG_JOIN_RESULT         = 0x2A1C  (was 0x2F0C)
    //   SMSG_LFG_READY_CHECK_UPDATE  = 0x2A22  (was 0x2F0E)
    info!(
        "[Bot {}] Step 8: Setting up LFG (role={})...",
        bot_index, bot.lfg_role
    );
    tokio::time::sleep(Duration::from_secs(1)).await;

    // CMSG_DF_SET_ROLES wire format (per LFGPackets.cpp::DFSetRoles::Read):
    //   bit:  hasPartyIndex (false here → 0)
    //   u8:   RolesDesired
    // ByteBuffer aligns to byte after bits, so the wire is [bit_byte=0x00, role].
    let role_data = vec![0x00, bot.lfg_role];
    send_encrypted_packet(&mut stream, &mut crypt, 0x3617, &role_data).await?;
    info!("[Bot {}] ✅ CMSG_DF_SET_ROLES sent", bot_index);
    tokio::time::sleep(Duration::from_millis(500)).await;

    // ── Step 9: Join Defense Protocol Alpha (259) ───────────────────────────
    info!(
        "[Bot {}] Step 9: Joining LFG dungeon {}...",
        bot_index, dungeon_id
    );
    let join_data = build_lfg_join(dungeon_id, bot.lfg_role);
    send_encrypted_packet(&mut stream, &mut crypt, 0x360B, &join_data).await?;
    info!("[Bot {}] ✅ CMSG_DF_JOIN sent", bot_index);

    // ── Step 10: Wait for LFG result ────────────────────────────────────────
    let mut result_code = 255u8;
    let mut detail_code = 255u8;

    // Read until we hit the configured overall budget. We stay in the queue past the initial
    // SMSG_LFG_JOIN_RESULT so LFGMgr has time to match all 5 bots, send a proposal,
    // collect accepts, and run the ready check — which is what proves group formation.
    // the queue and needs time to log in, set roles, and accept the proposal.
    info!("[Bot {}] LFG read window: {}s", bot_index, lfg_secs);
    let lfg_deadline = tokio::time::Instant::now() + Duration::from_secs(lfg_secs);
    let mut got_proposal = false;
    let mut group_formed = false;
    while tokio::time::Instant::now() < lfg_deadline {
        let remaining = lfg_deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            debug!("[Bot {}] LFG read budget exhausted", bot_index);
            break;
        }
        // C++ Opcodes.cpp routes SMSG_LFG_JOIN_RESULT / PROPOSAL_UPDATE / READY_CHECK_UPDATE /
        // TELEPORT_DENIED on CONNECTION_TYPE_REALM, while SMSG_LFG_PARTY_INFO / NEW_WORLD arrive
        // on CONNECTION_TYPE_INSTANCE. Poll both without cancelling partial frames.
        let routed = if let Some(realm) = realm_connection.as_mut() {
            match read_encrypted_packet_if_ready(
                &mut realm.stream,
                &mut realm.crypt,
                &mut realm.inflater,
                remaining.min(Duration::from_millis(5)),
                remaining,
                "lfg realm packet",
            )
            .await
            {
                Ok(Some(pkt)) => Ok(Some(pkt)),
                Ok(None) => {
                    let remaining =
                        lfg_deadline.saturating_duration_since(tokio::time::Instant::now());
                    read_encrypted_packet_if_ready(
                        &mut stream,
                        &mut crypt,
                        &mut server_inflater,
                        remaining.min(Duration::from_millis(5)),
                        remaining,
                        "lfg instance packet",
                    )
                    .await
                }
                Err(e) => Err(e),
            }
        } else {
            read_encrypted_packet_if_ready(
                &mut stream,
                &mut crypt,
                &mut server_inflater,
                remaining.min(Duration::from_millis(5)),
                remaining,
                "lfg instance packet",
            )
            .await
        };
        match routed {
            Ok(Some((op, payload))) => {
                result.seen_opcodes.push(format!("0x{:04X}", op));
                let parsed = parse_packet(op, &payload);
                info!("[Bot {}] 📦 {}", bot_index, parsed);

                if op == 0x2A1C {
                    // SMSG_LFG_JOIN_RESULT
                    // Use the proper parser — the result/detail bytes live AFTER the
                    // RideTicket prefix (PackedGuid + 12 bytes + 1 bit pad), not at offset 0.
                    if let Some(r) = packet_parser::parse_lfg_join_result(&payload) {
                        result_code = r.result;
                        detail_code = r.result_detail;
                        result.join_result = Some(r.result);
                        result.join_detail = Some(r.result_detail);
                        info!(
                            "[Bot {}] 🎯 LFG RESULT: result={}, detail={}",
                            bot_index, result_code, detail_code
                        );
                    }
                }

                if op == 0x2A2D {
                    // SMSG_LFG_PROPOSAL_UPDATE
                    info!(
                        "[Bot {}] 📜 SMSG_LFG_PROPOSAL_UPDATE ({} bytes)",
                        bot_index,
                        payload.len()
                    );
                    if let Some(resp) = build_proposal_response(&payload) {
                        send_encrypted_packet(&mut stream, &mut crypt, 0x3609, &resp).await?;
                        info!(
                            "[Bot {}] ✅ CMSG_DF_PROPOSAL_RESPONSE sent (Accepted=true)",
                            bot_index
                        );
                        got_proposal = true;
                        result.got_proposal = true;
                        result.accepted_proposal = true;
                    } else {
                        warn!(
                            "[Bot {}] Proposal payload too short to parse Ticket prefix",
                            bot_index
                        );
                    }
                }

                if op == 0x2A22 {
                    // SMSG_LFG_READY_CHECK_UPDATE
                    info!("[Bot {}] 📢 LFG Ready Check received", bot_index);
                    result.got_ready_check = true;
                    let ready_data = vec![1u8];
                    send_encrypted_packet(&mut stream, &mut crypt, 0x361C, &ready_data).await?;
                    info!(
                        "[Bot {}] ✅ CMSG_DF_READY_CHECK_RESPONSE sent (Ready=true)",
                        bot_index
                    );
                }

                if op == 0x2A36 {
                    // SMSG_LFG_PARTY_INFO — sent when group is committed
                    info!("[Bot {}] 🎉 SMSG_LFG_PARTY_INFO — group formed!", bot_index);
                    group_formed = true;
                    result.group_formed = true;
                    if auto_teleport {
                        send_encrypted_packet(&mut stream, &mut crypt, 0x3619, &[1u8]).await?;
                        info!(
                            "[Bot {}] ✅ CMSG_DF_TELEPORT sent (teleport_out=false)",
                            bot_index
                        );
                    }
                }

                if op == 0x2594 {
                    // SMSG_NEW_WORLD
                    info!(
                        "[Bot {}] 🌍 SMSG_NEW_WORLD ({} bytes) — replying with CMSG_WORLD_PORT_RESPONSE",
                        bot_index,
                        payload.len()
                    );
                    send_encrypted_packet(&mut stream, &mut crypt, 0x35FA, &[]).await?;
                    info!(
                        "[Bot {}] ✅ CMSG_WORLD_PORT_RESPONSE sent — should now be inside map",
                        bot_index
                    );
                    result.entered_world = true;
                }

                if op == 0x2A32 {
                    // SMSG_LFG_TELEPORT_DENIED (1 byte body, reason code high nibble)
                    let reason_byte = payload.first().copied().unwrap_or(0);
                    let reason = reason_byte >> 4;
                    warn!(
                        "[Bot {}] ⛔ SMSG_LFG_TELEPORT_DENIED reason={} (raw=0x{:02X})",
                        bot_index, reason, reason_byte
                    );
                    result.teleport_denied_reason = Some(reason);
                }
            }
            Ok(None) => continue,
            Err(e) => {
                warn!("[Bot {}] Error: {}", bot_index, e);
                break;
            }
        }
    }
    let _ = (got_proposal, group_formed); // mirrored in result; keep locals for readable logs while debugging

    tokio::time::sleep(Duration::from_secs(3)).await;
    info!(
        "[Bot {}] 🏁 Completed: result={}, detail={}",
        bot_index, result_code, detail_code
    );
    Ok::<BotRunResult, anyhow::Error>(result)
}
