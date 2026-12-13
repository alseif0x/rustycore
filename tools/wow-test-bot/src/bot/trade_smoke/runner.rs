// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Initiator/receiver trade-smoke phase runners and online DB verification.

use super::*;

async fn run_initiator(
    bot_index: usize,
    stream: &mut TcpStream,
    crypt: &mut WorldCrypt,
    server_inflater: &mut ServerPacketInflater,
    realm_connection: &mut Option<EncryptedWorldConnection>,
    options: &TradeSmokeOptions,
    result: &mut BotRunResult,
) -> Result<()> {
    let (partner_low, partner_high) = create_player_guid_raw(options.partner_guid, realm_id());
    send_trade_packet(
        bot_index,
        stream,
        crypt,
        CMSG_INITIATE_TRADE,
        "CMSG_INITIATE_TRADE",
        &build_initiate_trade(partner_low, partner_high),
    )
    .await?;

    loop {
        let waiting = "TRADE_STATUS INITIATED";
        match next_trade_event(
            bot_index,
            stream,
            crypt,
            server_inflater,
            realm_connection,
            options,
            waiting,
            result,
        )
        .await?
        {
            TradeEvent::Status(status) if status.status == TRADE_STATUS_INITIATED => {
                result.trade.trade_initiated_id = status.id;
                break;
            }
            TradeEvent::Status(status) => reject_unexpected_status(&status, waiting)?,
            TradeEvent::Updated(_) => bail!("TRADE_UPDATED arrived before INITIATED"),
        }
    }

    send_trade_packet(
        bot_index,
        stream,
        crypt,
        CMSG_SET_TRADE_ITEM,
        "CMSG_SET_TRADE_ITEM",
        &build_set_trade_item(0, TRADE_PACK_SLOT_BACKPACK, options.item_slot),
    )
    .await?;
    send_trade_packet(
        bot_index,
        stream,
        crypt,
        CMSG_SET_TRADE_GOLD,
        "CMSG_SET_TRADE_GOLD",
        &build_set_trade_gold(options.gold),
    )
    .await?;

    // B's side never changes, so its server state index normally stays at the
    // TradeData.h initial value; a WhichPlayer=1 update would describe it.
    let mut partner_state_index = TRADE_INITIAL_STATE_INDEX;
    loop {
        let waiting = "TRADE_STATUS ACCEPTED from the receiver";
        match next_trade_event(
            bot_index,
            stream,
            crypt,
            server_inflater,
            realm_connection,
            options,
            waiting,
            result,
        )
        .await?
        {
            TradeEvent::Status(status) if status.status == TRADE_STATUS_ACCEPTED => break,
            TradeEvent::Status(status) if status.status == TRADE_STATUS_UNACCEPTED => {}
            TradeEvent::Status(status) => reject_unexpected_status(&status, waiting)?,
            TradeEvent::Updated(update) if update.which_player == 1 => {
                partner_state_index = update.current_state_index;
            }
            TradeEvent::Updated(_) => {}
        }
    }
    result.trade.trade_partner_state_index = Some(partner_state_index);
    result.trade.trade_accept_state_index_sent = Some(partner_state_index);
    send_trade_packet(
        bot_index,
        stream,
        crypt,
        CMSG_ACCEPT_TRADE,
        "CMSG_ACCEPT_TRADE",
        &build_accept_trade(partner_state_index),
    )
    .await?;

    wait_for_trade_complete(
        bot_index,
        stream,
        crypt,
        server_inflater,
        realm_connection,
        options,
        result,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn run_receiver(
    bot_index: usize,
    stream: &mut TcpStream,
    crypt: &mut WorldCrypt,
    server_inflater: &mut ServerPacketInflater,
    realm_connection: &mut Option<EncryptedWorldConnection>,
    options: &TradeSmokeOptions,
    result: &mut BotRunResult,
) -> Result<()> {
    let expected_partner = create_player_guid_raw(options.partner_guid, realm_id());
    loop {
        let waiting = "TRADE_STATUS PROPOSED";
        match next_trade_event(
            bot_index,
            stream,
            crypt,
            server_inflater,
            realm_connection,
            options,
            waiting,
            result,
        )
        .await?
        {
            TradeEvent::Status(status) if status.status == TRADE_STATUS_PROPOSED => {
                if status.partner != Some(expected_partner) {
                    bail!(
                        "TRADE_STATUS PROPOSED partner {:?} is not the initiator {:?}",
                        status.partner,
                        expected_partner
                    );
                }
                result.trade.trade_proposed_partner_verified = true;
                break;
            }
            TradeEvent::Status(status) => reject_unexpected_status(&status, waiting)?,
            TradeEvent::Updated(_) => bail!("TRADE_UPDATED arrived before PROPOSED"),
        }
    }

    send_trade_packet(
        bot_index,
        stream,
        crypt,
        CMSG_BEGIN_TRADE,
        "CMSG_BEGIN_TRADE",
        &build_begin_trade(),
    )
    .await?;

    let mut initiated = false;
    let mut offer_index = None;
    while offer_index.is_none() {
        let waiting = if initiated {
            "TRADE_UPDATED with the initiator's item and gold"
        } else {
            "TRADE_STATUS INITIATED"
        };
        match next_trade_event(
            bot_index,
            stream,
            crypt,
            server_inflater,
            realm_connection,
            options,
            waiting,
            result,
        )
        .await?
        {
            TradeEvent::Status(status) if !initiated && status.status == TRADE_STATUS_INITIATED => {
                result.trade.trade_initiated_id = status.id;
                initiated = true;
            }
            TradeEvent::Status(status) if initiated && status.status == TRADE_STATUS_UNACCEPTED => {
            }
            TradeEvent::Status(status) => reject_unexpected_status(&status, waiting)?,
            TradeEvent::Updated(_) if !initiated => bail!("TRADE_UPDATED arrived before INITIATED"),
            TradeEvent::Updated(update) => {
                if update.which_player != 1 {
                    continue;
                }
                result.trade.trade_partner_state_index = Some(update.current_state_index);
                if trade_update_matches_offer(&update, options.item_entry, options.gold) {
                    offer_index = Some(update.current_state_index);
                }
            }
        }
    }
    let offer_index = offer_index.expect("loop exits with the offer index");
    result.trade.trade_accept_state_index_sent = Some(offer_index);
    send_trade_packet(
        bot_index,
        stream,
        crypt,
        CMSG_ACCEPT_TRADE,
        "CMSG_ACCEPT_TRADE",
        &build_accept_trade(offer_index),
    )
    .await?;

    wait_for_trade_complete(
        bot_index,
        stream,
        crypt,
        server_inflater,
        realm_connection,
        options,
        result,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn wait_for_trade_complete(
    bot_index: usize,
    stream: &mut TcpStream,
    crypt: &mut WorldCrypt,
    server_inflater: &mut ServerPacketInflater,
    realm_connection: &mut Option<EncryptedWorldConnection>,
    options: &TradeSmokeOptions,
    result: &mut BotRunResult,
) -> Result<()> {
    loop {
        let waiting = "TRADE_STATUS COMPLETE";
        match next_trade_event(
            bot_index,
            stream,
            crypt,
            server_inflater,
            realm_connection,
            options,
            waiting,
            result,
        )
        .await?
        {
            TradeEvent::Status(status) if status.status == TRADE_STATUS_COMPLETE => {
                result.trade.trade_completed = true;
                return Ok(());
            }
            TradeEvent::Status(status)
                if matches!(
                    status.status,
                    TRADE_STATUS_ACCEPTED | TRADE_STATUS_UNACCEPTED
                ) => {}
            TradeEvent::Status(status) => reject_unexpected_status(&status, waiting)?,
            TradeEvent::Updated(_) => {}
        }
    }
}

async fn verify_trade_db_online(options: &TradeSmokeOptions) -> Result<TradeDbState> {
    // C++ commits SaveInventoryAndGoldToDB for both players before sending
    // COMPLETE; allow a short settle for an asynchronous DB writer.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let expected = options.expected;
        let state = tokio::task::spawn_blocking(move || load_trade_db_state(&expected))
            .await
            .map_err(|error| anyhow!("trade DB worker join failed: {error}"))??;
        match check_trade_db_state(&state, &options.expected) {
            Ok(()) => return Ok(state),
            Err(error) if tokio::time::Instant::now() >= deadline => {
                return Err(error.context("trade was not committed to the characters DB online"));
            }
            Err(_) => tokio::time::sleep(Duration::from_millis(250)).await,
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_trade_smoke_phase_inner(
    bot_index: usize,
    bot: &config::BotConfig,
    stream: &mut TcpStream,
    crypt: &mut WorldCrypt,
    server_inflater: &mut ServerPacketInflater,
    realm_connection: &mut Option<EncryptedWorldConnection>,
    options: &TradeSmokeOptions,
    logged_out: &mut bool,
    result: &mut BotRunResult,
) -> Result<()> {
    let ack = build_move_init_active_mover_complete_payload(0);
    send_encrypted_packet(stream, crypt, CMSG_MOVE_INIT_ACTIVE_MOVER_COMPLETE, &ack).await?;
    pump_instance_socket(
        stream,
        crypt,
        server_inflater,
        Duration::from_millis(500),
        "trade pre-action drain",
        result,
    )
    .await?;

    if options.phase == TradeSmokePhase::VerifyRelog {
        loot_race::logout_and_wait_routed_like_cpp(
            bot_index,
            stream,
            crypt,
            server_inflater,
            realm_connection.as_mut(),
            bot.character_guid,
            result,
        )
        .await?;
        *logged_out = true;
        result.trade.trade_relog_verified = true;
        result.trade.trade_smoke_passed = Some(true);
        return Ok(());
    }

    wait_trade_barrier(&options.sync.ready, options, "world entry").await?;
    // Let both players be added to the shared map grid before the range check.
    pump_instance_socket(
        stream,
        crypt,
        server_inflater,
        Duration::from_secs(1),
        "trade peer-visibility drain",
        result,
    )
    .await?;

    match options.role {
        TradeRole::Initiator => {
            run_initiator(
                bot_index,
                stream,
                crypt,
                server_inflater,
                realm_connection,
                options,
                result,
            )
            .await?
        }
        TradeRole::Receiver => {
            run_receiver(
                bot_index,
                stream,
                crypt,
                server_inflater,
                realm_connection,
                options,
                result,
            )
            .await?
        }
    }
    info!("[Bot {bot_index}] ✅ trade COMPLETE observed");

    wait_trade_barrier(&options.sync.completed, options, "trade completion").await?;
    if options.role == TradeRole::Receiver {
        let state = verify_trade_db_online(options).await?;
        result.trade.trade_money_after = Some(state.receiver_money);
        result.trade.trade_db_verified_online = true;
        info!("[Bot {bot_index}] ✅ trade committed to the characters DB while online");
    }
    // Neither session logs out (and re-saves) before the online check ran.
    wait_trade_barrier(&options.sync.verified, options, "online DB verification").await?;
    if options.role == TradeRole::Initiator {
        result.trade.trade_db_verified_online = true;
    }

    loot_race::logout_and_wait_routed_like_cpp(
        bot_index,
        stream,
        crypt,
        server_inflater,
        realm_connection.as_mut(),
        bot.character_guid,
        result,
    )
    .await?;
    *logged_out = true;
    result.trade.trade_smoke_passed = Some(true);
    Ok(())
}

/// `run_post_login_smoke_phase` arm. A failure cancels the peer at once so it
/// does not wait for its own timeout, and best-effort cancels the open trade
/// (`HandleCancelTradeOpcode`) before the generic logout path runs.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn run_trade_smoke_phase(
    bot_index: usize,
    bot: &config::BotConfig,
    stream: &mut TcpStream,
    crypt: &mut WorldCrypt,
    server_inflater: &mut ServerPacketInflater,
    realm_connection: &mut Option<EncryptedWorldConnection>,
    options: &TradeSmokeOptions,
    logged_out: &mut bool,
    result: &mut BotRunResult,
) -> Result<()> {
    let outcome = run_trade_smoke_phase_inner(
        bot_index,
        bot,
        stream,
        crypt,
        server_inflater,
        realm_connection,
        options,
        logged_out,
        result,
    )
    .await;
    if let Err(error) = &outcome {
        options
            .sync
            .cancel(format!("{:?} failed: {error:#}", options.role));
        if !*logged_out && !result.trade.trade_completed {
            let _ = send_encrypted_packet(stream, crypt, CMSG_CANCEL_TRADE, &[]).await;
        }
    }
    outcome
}
