//! Void storage operations for the QA bot.
//!
//! Moved out of main.rs under #630. Behaviour is preserved.

use super::*;

mod post_login;
mod result_init;

pub(crate) async fn run_bot_with_void_storage(
    bot: config::BotConfig,
    dungeon_id: u32,
    lfg_secs: u64,
    auto_teleport: bool,
    login_only: bool,
    stand_state_options: Option<StandStateSmokeOptions>,
    bank_options: Option<BankSmokeOptions>,
    homebind_options: Option<HomebindSmokeOptions>,
    inventory_swap_options: Option<InventorySwapSmokeOptions>,
    vendor_options: Option<VendorSmokeOptions>,
    rested_xp_options: Option<RestedXpSmokeOptions>,
    loot_race_options: Option<loot_race::LootRaceOptions>,
    group_capacity_options: Option<loot_race::GroupCapacityRaceOptions>,
    equipment_set_options: Option<EquipmentSetSmokeOptions>,
    quest_options: Option<QuestSmokeOptions>,
    void_storage_options: Option<VoidStorageSmokeOptions>,
    detour_chase_options: Option<DetourChaseCaptureOptions>,
    creature_spell_options: Option<CreatureSpellCaptureOptions>,
    cast_lifecycle_options: Option<cast_lifecycle::Options>,
    post_login_smoke: Option<PostLoginSmokeOptions>,
) -> Result<BotRunResult> {
    let bot_index = bot.account_id as usize;
    let void_storage_query_capture = void_storage_options
        .as_ref()
        .is_some_and(|options| options.phase == VoidStorageSmokePhase::QueryCapture);
    let mut result = result_init::initial_bot_run_result(
        &bot,
        dungeon_id,
        login_only,
        void_storage_query_capture,
        stand_state_options.as_ref(),
        bank_options.as_ref(),
        homebind_options.as_ref(),
        inventory_swap_options.as_ref(),
        vendor_options.as_ref(),
        rested_xp_options.as_ref(),
        loot_race_options.as_ref(),
        group_capacity_options.as_ref(),
        equipment_set_options.as_ref(),
        quest_options.as_ref(),
        void_storage_options.as_ref(),
        detour_chase_options.as_ref(),
        creature_spell_options.as_ref(),
        cast_lifecycle_options.as_ref(),
        post_login_smoke.as_ref(),
    );

    let mut acquisition_plan = spell_acquisition::load()?;
    let login_save_before = if login_save::enabled() {
        if !login_only {
            bail!("login save check requires login-only mode");
        }
        let selected = bot.clone();
        Some(tokio::task::spawn_blocking(move || login_save::preflight(&selected)).await??)
    } else {
        None
    };

    // ── Step 1: Prepare the World session key ────────────────────────────────
    // The guarded equipment-set QA writes a fresh 64-byte fixture key for each
    // verified disposable account. Group-capacity QA may instead reuse a
    // configured 64-byte fixture key. Otherwise live BNet SRP6 computes
    // (login_ticket, K_32), where
    // K = SHA256(broken_evidence_le(S)), and expands it to K || SHA256(K).
    // Either path writes account.session_key_bnet before CMSG_AUTH_SESSION.
    info!(
        "[Bot {}] Step 1: Preparing World session key (configured group fixture or live SRP6 via {}:{})",
        bot_index,
        bnet_host(),
        bnet_port()
    );

    let configured_group_session_key = group_capacity_options
        .as_ref()
        .filter(|_| !bot.session_key_bnet.trim().is_empty())
        .map(|_| {
            hex::decode(bot.session_key_bnet.trim()).map_err(|error| {
                anyhow!(
                    "Configured group-capacity session_key_bnet for {} is not hex: {error}",
                    bot.account
                )
            })
        })
        .transpose()?;
    let generated_equipment_session_key = equipment_set_options.as_ref().map(|_| {
        let mut session_key = vec![0u8; 64];
        rand::thread_rng().fill_bytes(&mut session_key);
        session_key
    });
    let (session_key, used_fixture_session_key) =
        if let Some(session_key) = generated_equipment_session_key {
            (session_key, true)
        } else if let Some(session_key) = configured_group_session_key {
            if session_key.len() != 64 {
                bail!(
                    "Configured group-capacity session_key_bnet for {} has {} bytes, expected 64",
                    bot.account,
                    session_key.len()
                );
            }
            (session_key, true)
        } else {
            // Rusty's current BNet bot endpoint keeps challenge state that
            // cannot safely serve multiple fallback logins at once. Serialize
            // only this authentication exchange; all World connections and
            // the actual group accept race remain concurrent.
            let group_capacity_auth_guard = if let Some(options) = group_capacity_options.as_ref() {
                Some(options.auth_serial.lock().await)
            } else {
                None
            };
            let bnet_url = format!("https://{}:{}", bnet_host(), bnet_port());
            let (login_ticket, session_key_32) =
                bot_srp6::authenticate_bot(&bnet_url, &bot.account, &bot.password)
                    .await
                    .map_err(|e| anyhow!("Bot SRP6 failed: {}", e))?;
            drop(group_capacity_auth_guard);
            let _ = login_ticket; // BNet proof only; World auth uses the derived key.
            if session_key_32.len() != 32 {
                bail!(
                    "Bot SRP6 returned K of unexpected length: {}",
                    session_key_32.len()
                );
            }
            (expand_session_key(&session_key_32).to_vec(), false)
        };

    let account_for_db = bot.account.clone();
    let session_key_for_db = session_key.clone();
    let realm_id_for_db = realm_id();
    let world_auth_context = tokio::task::spawn_blocking(move || {
        prepare_world_auth_context(&account_for_db, &session_key_for_db, realm_id_for_db)
    })
    .await
    .map_err(|e| anyhow!("DB worker join failed for {}: {}", bot.account, e))?
    .map_err(|e| {
        anyhow!(
            "Failed to prepare world auth context for {}: {}",
            bot.account,
            e
        )
    })?;
    let wow_username = world_auth_context.username.clone();

    if used_fixture_session_key {
        info!(
            "[Bot {}] ✅ guarded fixture session key prepared (64B)",
            bot_index
        );
    } else {
        info!("[Bot {}] ✅ LoginTicket received", bot_index);
        info!("[Bot {}] ✅ K (live, 32B) received", bot_index);
    }
    info!(
        "[Bot {}] ✅ session_key_bnet (64B) written to account `{}`; realm build {} auth seed loaded",
        bot_index, wow_username, world_auth_context.realm_build
    );

    if let Some(quest_options) = &quest_options {
        if quest_smoke_needs_prelogin_db_setup(quest_options) {
            let bot_for_db = bot.clone();
            let options_for_db = quest_options.clone();
            result.quest_character_before = tokio::task::spawn_blocking(move || {
                prepare_quest_smoke_before_login(&bot_for_db, &options_for_db)
            })
            .await
            .map_err(|e| anyhow!("Quest smoke setup DB worker join failed: {}", e))??;
        }
    }

    // From here on the quest columns may be mutated. Every exit of the run
    // body below, `?`/`bail!` included, goes through the restore guard.
    let quest_restore_snapshot = result.quest_character_before;
    let quest_restore_bot = bot.clone();
    let quest_restore_id = quest_options
        .as_ref()
        .and_then(|options| options.expected_quest_id);
    let run_after_quest_prepare = async move {
        if let Some(quest_options) = &quest_options {
            if quest_options.objective_persist {
                let bot_for_db = bot.clone();
                let quest_id = quest_options
                    .expected_quest_id
                    .ok_or_else(|| anyhow!("Objective persistence requested without quest id"))?;
                result.quest_objective_db_before = tokio::task::spawn_blocking(move || {
                    load_bot_quest_objectives(&bot_for_db, quest_id)
                })
                .await
                .map_err(|e| anyhow!("Quest objective before-load worker join failed: {}", e))??;
            }
        }

        // ── Step 2: Connect to World Server ─────────────────────────────────────
        info!(
            "[Bot {}] Step 2: Connecting to World Server {}:{}",
            bot_index,
            world_host(),
            world_port()
        );
        let world_addr = format!("{}:{}", world_host(), world_port());
        let mut stream =
            tokio::time::timeout(INITIAL_NETWORK_IO_TIMEOUT, TcpStream::connect(&world_addr))
                .await
                .map_err(|_| anyhow!("Timed out connecting to world server {world_addr}"))?
                .map_err(|e| anyhow!("Failed to connect to world server: {}", e))?;
        info!("[Bot {}] ✅ TCP connected", bot_index);

        // ── Step 3: World Server Handshake ──────────────────────────────────────
        info!("[Bot {}] Step 3: Handshake...", bot_index);
        let mut init_buf = vec![0u8; 256];
        let n = tokio::time::timeout(INITIAL_NETWORK_IO_TIMEOUT, stream.read(&mut init_buf))
            .await
            .map_err(|_| anyhow!("Timed out reading SERVER_INIT"))??;
        if !init_buf[..n].starts_with(&SERVER_INIT[..SERVER_INIT.len().min(n)]) {
            bail!(
                "Unexpected server init: {:?}",
                String::from_utf8_lossy(&init_buf[..n])
            );
        }
        info!("[Bot {}] ✅ SERVER_INIT received", bot_index);

        tokio::time::timeout(INITIAL_NETWORK_IO_TIMEOUT, async {
            stream.write_all(CLIENT_INIT).await?;
            stream.flush().await
        })
        .await
        .map_err(|_| anyhow!("Timed out writing CLIENT_INIT"))??;
        info!("[Bot {}] ✅ CLIENT_INIT sent", bot_index);

        // ── Step 4: Read SMSG_AUTH_CHALLENGE ────────────────────────────────────
        info!("[Bot {}] Step 4: Reading SMSG_AUTH_CHALLENGE...", bot_index);
        let (opcode, challenge_data) = tokio::time::timeout(
            INITIAL_NETWORK_IO_TIMEOUT,
            read_unencrypted_packet(&mut stream),
        )
        .await
        .map_err(|_| anyhow!("Timed out reading SMSG_AUTH_CHALLENGE"))??;
        if opcode != 0x3048 {
            bail!(
                "Expected SMSG_AUTH_CHALLENGE (0x3048), got 0x{:04X}",
                opcode
            );
        }
        if challenge_data.len() < 48 {
            bail!(
                "SMSG_AUTH_CHALLENGE too short: {} bytes",
                challenge_data.len()
            );
        }
        let server_challenge: [u8; 16] = challenge_data[32..48].try_into()?;
        info!("[Bot {}] ✅ SMSG_AUTH_CHALLENGE received", bot_index);

        // ── Step 5: Send CMSG_AUTH_SESSION ──────────────────────────────────────
        info!(
            "[Bot {}] Step 5: Sending CMSG_AUTH_SESSION (build={})...",
            bot_index,
            client_build()
        );
        let local_challenge: [u8; 16] = rand::random();
        let digest = compute_auth_digest(
            &local_challenge,
            &server_challenge,
            &session_key,
            &world_auth_context.win64_auth_seed,
        );
        let derived_session_key =
            derive_realm_session_key(&session_key, &local_challenge, &server_challenge);

        // RealmJoinTicket on the worldserver side is the WoW account name (account.username),
        // World auth uses the game-account username and `session_key_bnet`, not a
        // BNet login ticket (sending that ticket yields "unknown account").
        let auth_data =
            build_cmsg_auth_session(realm_id(), &local_challenge, &digest, &wow_username);
        send_unencrypted_packet(&mut stream, 0x3765, &auth_data).await?;
        info!("[Bot {}] ✅ CMSG_AUTH_SESSION sent", bot_index);

        // ── Step 6: Wait for SMSG_AUTH_RESPONSE & encryption activation ─────────
        info!(
            "[Bot {}] Step 6: Waiting for auth response & encryption...",
            bot_index
        );
        let mut world_crypt: Option<WorldCrypt> = None;
        let mut encrypted = false;

        for _ in 0..10 {
            match tokio::time::timeout(Duration::from_secs(5), read_unencrypted_packet(&mut stream))
                .await
            {
                Ok(Ok((op, payload))) => {
                    result.seen_opcodes.push(format!("0x{:04X}", op));
                    let parsed = parse_packet(op, &payload);
                    info!("[Bot {}] 📦 {}", bot_index, parsed);

                    if op == 0x256D {
                        // SMSG_AUTH_RESPONSE
                        info!("[Bot {}] ✅ SMSG_AUTH_RESPONSE received", bot_index);
                    } else if op == 0x3049 {
                        // SMSG_ENTER_ENCRYPTED_MODE
                        info!("[Bot {}] ✅ SMSG_ENTER_ENCRYPTED_MODE received", bot_index);

                        let enc_key = derive_encryption_key(
                            &session_key,
                            &local_challenge,
                            &server_challenge,
                        );
                        info!("[Bot {}] Encryption initialized", bot_index);

                        // Server's WorldPacketCrypt increments _clientCounter / _serverCounter
                        // on every packet — including the unencrypted SMSG_AUTH_CHALLENGE,
                        // SMSG_ENTER_ENCRYPTED_MODE, CMSG_AUTH_SESSION, and CMSG_ENTER_ENCRYPTED_MODE_ACK
                        // exchanges that happen before _authCrypt.Init() is called. By the
                        // time the first AES-GCM packet flies, both counters are at 2.
                        world_crypt = Some(WorldCrypt::new_with_counters(&enc_key, 2, 2));
                        encrypted = true;

                        // Send ACK
                        send_unencrypted_packet(&mut stream, 0x3767, &[]).await?;
                        info!("[Bot {}] ✅ CMSG_ENTER_ENCRYPTED_MODE_ACK sent", bot_index);
                        break;
                    } else if op == 0x256E {
                        // SMSG_AUTH_RESPONSE (error variant)
                        warn!(
                            "[Bot {}] ⚠️ Auth response error code: {:?}",
                            bot_index,
                            payload.get(0)
                        );
                    }
                }
                Ok(Err(e)) => {
                    warn!("[Bot {}] Error reading packet: {}", bot_index, e);
                    break;
                }
                Err(_) => {
                    warn!("[Bot {}] Timeout waiting for encryption", bot_index);
                    break;
                }
            }
        }

        if !encrypted {
            bail!("Encryption not established");
        }
        result.world_auth = true;
        let mut crypt = world_crypt.take().unwrap();
        let mut server_inflater = ServerPacketInflater::default();
        let mut realm_connection: Option<EncryptedWorldConnection> = None;
        let mut cast_lifecycle_controller = cast_lifecycle_options.clone().map(|options| {
            cast_lifecycle::Controller::new(options, bot.character_guid, realm_id())
        });

        // ── Step 7a: Enumerate Characters ──────────────────────────────────────
        // The worldserver gates HandlePlayerLoginOpcode on `_legitCharacters` being
        // populated, which only happens after CMSG_ENUM_CHARACTERS is processed.
        // Skipping this step results in "Trying to login with a character of another account".
        info!(
            "[Bot {}] Step 7a: Sending CMSG_ENUM_CHARACTERS...",
            bot_index
        );
        send_encrypted_packet(&mut stream, &mut crypt, 0x35E9, &[]).await?;

        let mut enum_ok = false;
        for _ in 0..20 {
            match tokio::time::timeout(
                Duration::from_secs(3),
                read_encrypted_packet(&mut stream, &mut crypt, &mut server_inflater),
            )
            .await
            {
                Ok(Ok((op, _payload))) => {
                    if op == 0x2583 {
                        // SMSG_ENUM_CHARACTERS_RESULT
                        info!(
                            "[Bot {}] ✅ SMSG_ENUM_CHARACTERS_RESULT received",
                            bot_index
                        );
                        enum_ok = true;
                        break;
                    }
                }
                Ok(Err(e)) => {
                    warn!("[Bot {}] Enum read error: {}", bot_index, e);
                    break;
                }
                Err(_) => { /* fall through to retry */ }
            }
        }
        if !enum_ok {
            bail!("Did not receive SMSG_ENUM_CHARACTERS_RESULT");
        }
        result.enum_characters = true;

        // ── Step 7b: Player Login ──────────────────────────────────────────────
        info!(
            "[Bot {}] Step 7b: Sending CMSG_PLAYER_LOGIN (guid={})...",
            bot_index, bot.character_guid
        );
        let login_data = build_player_login(bot.character_guid, realm_id(), 500.0);
        send_encrypted_packet(&mut stream, &mut crypt, 0x35EB, &login_data).await?;
        info!("[Bot {}] ✅ CMSG_PLAYER_LOGIN sent", bot_index);

        let mut login_ok = false;
        let expected_known_spells = std::env::var("WOW_BOT_LOGIN_EXPECT_KNOWN_SPELLS")
            .ok()
            .map(|raw| parse_login_known_spells_expectation(&raw))
            .transpose()?;
        if expected_known_spells.is_some() && !login_only {
            bail!("WOW_BOT_LOGIN_EXPECT_KNOWN_SPELLS requires login-only mode");
        }
        let require_known_spells = login_only
            && (login_save_before.is_some()
                || expected_known_spells.is_some()
                || std::env::var("WOW_BOT_LOGIN_REQUIRE_KNOWN_SPELLS")
                    .is_ok_and(|value| is_truthy(&value)));
        let mut known_spells_seen = false;
        let mut saved_known_spells = None;
        let mut loot_race_target_seen = false;
        let mut vendor_target_seen: Option<DiscoveredCreatureGuid> = None;
        let mut void_storage_target_seen: Option<DiscoveredCreatureGuid> = None;
        let mut detour_chase_target_seen: Option<DiscoveredCreatureGuid> = None;
        let mut creature_spell_target_seen: Option<DiscoveredCreatureGuid> = None;
        let mut post_login_smoke_login = PostLoginSmokeLoginState::default();
        let login_budget = LoginVerifyBudget::new(LOGIN_VERIFY_TIMEOUT);
        while let Some(read_timeout) = login_budget.next_read_timeout() {
            match tokio::time::timeout(
                read_timeout,
                read_encrypted_packet(&mut stream, &mut crypt, &mut server_inflater),
            )
            .await
            {
                Ok(Ok((op, payload))) => {
                    result.seen_opcodes.push(format!("0x{:04X}", op));
                    login_stream::observe_login_packet(realm_connection.is_some(), op, &mut result);
                    let controller_observation = match cast_lifecycle_controller.as_mut() {
                        Some(controller) => Some(
                            controller
                                .observe_packet(
                                    realm_connection.is_some(),
                                    op,
                                    &payload,
                                    &mut stream,
                                    &mut crypt,
                                    &mut realm_connection,
                                )
                                .await,
                        ),
                        None => None,
                    };
                    if let Some(Err(error)) = controller_observation {
                        if let Some(controller) = cast_lifecycle_controller.take() {
                            cast_lifecycle::abort_login(
                                controller,
                                format!("initial login controller failed: {error}"),
                                &mut stream,
                                &mut realm_connection,
                                &mut result,
                            )
                            .await;
                            return Ok(result);
                        }
                    }
                    if op == crate::chat_say::SMSG_CHAT {
                        crate::chat_say::record(&payload, &mut result);
                    }
                    if op == SMSG_SEND_KNOWN_SPELLS {
                        let decoded = match decode_login_known_spells_like_cpp(&payload) {
                            Ok(decoded) => decoded,
                            Err(error) => {
                                if let Some(controller) = cast_lifecycle_controller.take() {
                                    cast_lifecycle::abort_login(
                                        controller,
                                        format!("SMSG_SEND_KNOWN_SPELLS decode failed: {error}"),
                                        &mut stream,
                                        &mut realm_connection,
                                        &mut result,
                                    )
                                    .await;
                                    return Ok(result);
                                }
                                return Err(error);
                            }
                        };
                        if !decoded.initial_login {
                            bail!("login SMSG_SEND_KNOWN_SPELLS has InitialLogin=false");
                        }
                        if let Some(expected) = expected_known_spells.as_ref() {
                            if decoded.known_spells != *expected {
                                bail!(
                                    "SMSG_SEND_KNOWN_SPELLS mismatch: expected {:?}, received {:?}",
                                    expected,
                                    decoded.known_spells
                                );
                            }
                        }
                        known_spells_seen = true;
                        saved_known_spells = Some(decoded.clone());
                        info!(
                            "[Bot {}] ✅ SMSG_SEND_KNOWN_SPELLS received (known={}, favorites={})",
                            bot_index,
                            decoded.known_spells.len(),
                            decoded.favorite_spells.len()
                        );
                    }
                    if let Some(options) = loot_race_options.as_ref() {
                        if let Some(counter) =
                            loot_race::target_seen_in_update(options, op, &payload)?
                        {
                            loot_race_target_seen = true;
                            result.loot_race_target_runtime_counter = Some(counter);
                        }
                    }
                    if let Some(options) = vendor_options.as_ref() {
                        let candidate = (op == SMSG_UPDATE_OBJECT)
                            .then(|| {
                                find_creature_guid_near_position_in_update_object(
                                    &payload,
                                    options.vendor.map_id,
                                    options.vendor.entry,
                                    options.vendor.x as f32,
                                    options.vendor.y as f32,
                                    options.vendor.z as f32,
                                    options.target_match_radius,
                                    (options.vendor.guid_counter != 0).then_some(
                                        options.vendor.guid_counter & OBJECT_GUID_COUNTER_MASK,
                                    ),
                                )
                            })
                            .flatten();
                        if let Some(candidate) = candidate {
                            match vendor_target_seen {
                                Some(previous)
                                    if (previous.low, previous.high)
                                        != (candidate.low, candidate.high) =>
                                {
                                    bail!(
                                        "vendor login discovery produced two different live candidates near SQL spawn {}",
                                        options.vendor.spawn_guid
                                    );
                                }
                                _ => vendor_target_seen = Some(candidate),
                            }
                        }
                    }
                    observe_post_login_smoke_login_packet(
                        post_login_smoke.as_ref(),
                        op,
                        &payload,
                        &mut post_login_smoke_login,
                    )?;
                    if let Some(options) = void_storage_options.as_ref() {
                        let expected_counter = (!options.discover_runtime_guid).then_some(
                            options.vault_keeper.guid_counter & OBJECT_GUID_COUNTER_MASK,
                        );
                        let candidate = (op == SMSG_UPDATE_OBJECT)
                            .then(|| {
                                find_creature_guid_near_position_in_update_object(
                                    &payload,
                                    options.vault_keeper.map_id,
                                    options.vault_keeper.entry,
                                    options.vault_keeper.x as f32,
                                    options.vault_keeper.y as f32,
                                    options.vault_keeper.z as f32,
                                    10.0,
                                    expected_counter,
                                )
                            })
                            .flatten();
                        if let Some(candidate) = candidate {
                            match void_storage_target_seen {
                                Some(previous)
                                    if (previous.low, previous.high)
                                        != (candidate.low, candidate.high) =>
                                {
                                    bail!(
                                        "void-storage login discovery produced two different live candidates near SQL spawn {}",
                                        options.vault_keeper.spawn_guid
                                    );
                                }
                                _ => void_storage_target_seen = Some(candidate),
                            }
                        }
                    }
                    if let Some(options) = detour_chase_options.as_ref() {
                        let candidates = (op == SMSG_UPDATE_OBJECT)
                            .then(|| {
                                find_creature_guids_near_position_in_update_object(
                                    &payload,
                                    options.map_id,
                                    options.target_entry,
                                    options.target_x,
                                    options.target_y,
                                    options.target_z,
                                    DETOUR_CHASE_TARGET_MATCH_RADIUS,
                                    None,
                                )
                            })
                            .unwrap_or_default();
                        if candidates.len() > 1 {
                            bail!(
                                "detour login discovery found {} same-entry live candidates inside the pinned spawn radius",
                                candidates.len()
                            );
                        }
                        if let Some(candidate) = candidates.into_iter().next() {
                            match detour_chase_target_seen {
                                Some(previous)
                                    if (previous.low, previous.high)
                                        != (candidate.low, candidate.high) =>
                                {
                                    bail!(
                                        "detour login discovery produced two different live candidates for pinned spawn {}",
                                        options.target_spawn_guid
                                    );
                                }
                                _ => detour_chase_target_seen = Some(candidate),
                            }
                        }
                    }
                    if creature_spell_options.is_some() {
                        if op == SMSG_SPELL_START {
                            bail!(
                                "creature began casting during login before the bot's body-pull heartbeat; the pre-login position is not isolated"
                            );
                        }
                        let candidates = (op == SMSG_UPDATE_OBJECT)
                            .then(|| {
                                find_creature_guids_near_position_in_update_object(
                                    &payload,
                                    CREATURE_SPELL_FIXTURE_MAP_ID,
                                    CREATURE_SPELL_FIXTURE_ENTRY,
                                    CREATURE_SPELL_FIXTURE_X,
                                    CREATURE_SPELL_FIXTURE_Y,
                                    CREATURE_SPELL_FIXTURE_Z,
                                    CREATURE_SPELL_TARGET_MATCH_RADIUS,
                                    None,
                                )
                            })
                            .unwrap_or_default();
                        if candidates.len() > 1 {
                            bail!(
                                "creature spell login discovery found {} same-entry live candidates inside the pinned spawn radius",
                                candidates.len()
                            );
                        }
                        if let Some(candidate) = candidates.into_iter().next() {
                            match creature_spell_target_seen {
                                Some(previous)
                                    if (previous.low, previous.high)
                                        != (candidate.low, candidate.high) =>
                                {
                                    bail!(
                                        "creature spell login discovery produced two different live candidates for pinned spawn {}",
                                        CREATURE_SPELL_FIXTURE_SPAWN_GUID
                                    );
                                }
                                _ => creature_spell_target_seen = Some(candidate),
                            }
                        }
                    }
                    if let Some(options) = quest_options.as_ref() {
                        record_quest_objective_login_signal(op, &payload, options, &mut result);
                    }
                    if let Some(options) = equipment_set_options.as_ref() {
                        record_equipment_set_login_signal(op, &payload, options, &mut result)?;
                    }
                    if let Some(options) = inventory_swap_options.as_ref() {
                        if op == SMSG_UPDATE_OBJECT {
                            record_issue20_item_create_evidence(
                                &payload,
                                options,
                                bot.character_guid,
                                &mut result,
                            )?;
                        }
                    }
                    if let Some(plan) = acquisition_plan.as_mut() {
                        plan.observe_login(op, &payload, &mut stream, &mut crypt)
                            .await?;
                    }
                    let acquisition_ready =
                        acquisition_plan.as_ref().is_none_or(|p| p.login_ready());
                    if op == 0x2597 {
                        // SMSG_LOGIN_VERIFY_WORLD
                        info!("[Bot {}] ✅ SMSG_LOGIN_VERIFY_WORLD received", bot_index);
                        login_ok = true;
                        let equipment_set_login_ready = equipment_set_options
                            .as_ref()
                            .is_none_or(|_| result.equipment_set_load_seen);
                        let void_storage_login_ready =
                            void_storage_options.as_ref().is_none_or(|options| {
                                void_storage_login_target_ready(
                                    options.discover_runtime_guid,
                                    void_storage_target_seen.is_some(),
                                )
                            });
                        let inventory_swap_login_ready = inventory_swap_options
                            .as_ref()
                            .is_none_or(|_| result.inventory_swap_item_create_sha256.is_some());
                        if login_known_spells_ready(
                            login_ok,
                            require_known_spells,
                            known_spells_seen,
                        ) && realm_connection.is_some()
                            && equipment_set_login_ready
                            && void_storage_login_ready
                            && inventory_swap_login_ready
                            && acquisition_ready
                        {
                            break;
                        }
                        // Routing-sensitive captures validate both connections, so
                        // keep reading the realm socket until SMSG_CONNECT_TO has
                        // created and authenticated a distinct instance socket.
                        continue;
                    }

                    if op == 0x304D {
                        let connect_to = match parse_connect_to(&payload) {
                            Some(connect_to) => connect_to,
                            None => {
                                let error = anyhow!("Unable to parse SMSG_CONNECT_TO payload");
                                if let Some(controller) = cast_lifecycle_controller.take() {
                                    cast_lifecycle::abort_login(
                                        controller,
                                        error.to_string(),
                                        &mut stream,
                                        &mut realm_connection,
                                        &mut result,
                                    )
                                    .await;
                                    return Ok(result);
                                }
                                return Err(error);
                            }
                        };
                        info!(
                            "[Bot {}] SMSG_CONNECT_TO: {}:{} serial={} con={}",
                            bot_index,
                            connect_to.address,
                            connect_to.port,
                            connect_to.serial,
                            connect_to.connection_type
                        );
                        let (instance_stream, instance_crypt) =
                            match connect_to_instance(bot_index, &connect_to, &derived_session_key)
                                .await
                            {
                                Ok(connection) => connection,
                                Err(error) => {
                                    if let Some(controller) = cast_lifecycle_controller.take() {
                                        cast_lifecycle::abort_login(
                                            controller,
                                            format!("instance auth handoff failed: {error}"),
                                            &mut stream,
                                            &mut realm_connection,
                                            &mut result,
                                        )
                                        .await;
                                        return Ok(result);
                                    }
                                    return Err(error);
                                }
                            };
                        // The server keeps cross-socket ordering fences alive after
                        // SMSG_CONNECT_TO, so the realm socket must stay open on every
                        // mode: closing it makes the realm writer disappear before it
                        // acknowledges the fence and the session is kicked with
                        // "login packet sequence failed".
                        if realm_connection.is_some() {
                            bail!("Routing smoke received more than one SMSG_CONNECT_TO");
                        }
                        let realm_stream = std::mem::replace(&mut stream, instance_stream);
                        let realm_crypt = std::mem::replace(&mut crypt, instance_crypt);
                        let realm_inflater = std::mem::take(&mut server_inflater);
                        realm_connection = Some(EncryptedWorldConnection {
                            stream: realm_stream,
                            crypt: realm_crypt,
                            inflater: realm_inflater,
                        });
                        info!("[Bot {}] ✅ Instance socket authenticated", bot_index);
                        let void_storage_login_ready =
                            void_storage_options.as_ref().is_none_or(|options| {
                                void_storage_login_target_ready(
                                    options.discover_runtime_guid,
                                    void_storage_target_seen.is_some(),
                                )
                            });
                        let inventory_swap_login_ready = inventory_swap_options
                            .as_ref()
                            .is_none_or(|_| result.inventory_swap_item_create_sha256.is_some());
                        if login_ok
                            && void_storage_login_ready
                            && inventory_swap_login_ready
                            && acquisition_ready
                        {
                            break;
                        }
                    } else if op == 0x304B {
                        // SMSG_RESUME_COMMS
                        info!("[Bot {}] ✅ SMSG_RESUME_COMMS received", bot_index);
                    }
                    if equipment_set_options.is_some()
                        && login_ok
                        && result.equipment_set_load_seen
                        && realm_connection.is_some()
                    {
                        break;
                    }
                    if inventory_swap_options.is_some()
                        && login_ok
                        && result.inventory_swap_item_create_sha256.is_some()
                        && realm_connection.is_some()
                    {
                        break;
                    }
                    if require_known_spells
                        && login_known_spells_ready(login_ok, true, known_spells_seen)
                        && acquisition_ready
                    {
                        break;
                    }
                }
                Ok(Err(e)) => {
                    warn!("[Bot {}] Login read error: {}", bot_index, e);
                    if let Some(controller) = cast_lifecycle_controller.take() {
                        cast_lifecycle::abort_login(
                            controller,
                            format!("login stream read failed: {e}"),
                            &mut stream,
                            &mut realm_connection,
                            &mut result,
                        )
                        .await;
                        return Ok(result);
                    }
                    break;
                }
                // A quiet five-second slice does not invalidate an otherwise
                // healthy login. The absolute deadline above remains the guard.
                Err(_) => continue,
            }
        }
        if !login_ok {
            if let Some(controller) = cast_lifecycle_controller.take() {
                cast_lifecycle::abort_login(
                    controller,
                    "login window ended before LOGIN_VERIFY_WORLD".to_string(),
                    &mut stream,
                    &mut realm_connection,
                    &mut result,
                )
                .await;
                return Ok(result);
            }
            bail!("Login verification failed");
        }
        if require_known_spells && !known_spells_seen {
            bail!("Login verification did not reach SMSG_SEND_KNOWN_SPELLS");
        }
        if inventory_swap_options.is_some() && result.inventory_swap_item_create_sha256.is_none() {
            bail!("issue #20 item CREATE_OBJECT was not observed during the login window");
        }
        result.player_login_verified = true;

        post_login::run_post_login_and_lfg(post_login::PostLoginContext {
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
            void_storage_options,
            detour_chase_options,
            creature_spell_options,
            post_login_smoke,
            acquisition_plan,
            login_save_before,
            stream,
            crypt,
            server_inflater,
            realm_connection,
            cast_lifecycle_controller,
            saved_known_spells,
            loot_race_target_seen,
            vendor_target_seen,
            void_storage_target_seen,
            detour_chase_target_seen,
            creature_spell_target_seen,
            post_login_smoke_login,
            result,
        })
        .await
    };
    let outcome = run_after_quest_prepare.await;
    finish_quest_run_with_restore(bot_index, outcome, quest_restore_snapshot, |snapshot| {
        restore_quest_character_blocking(quest_restore_bot, snapshot, quest_restore_id)
    })
    .await
}
