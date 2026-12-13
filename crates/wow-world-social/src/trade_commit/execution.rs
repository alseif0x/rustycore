// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Trade-commit orchestration, pending-commit parking, and post-commit item/money application.

use super::*;

/// `CMSG_ACCEPT_TRADE` (C++ `HandleAcceptTradeOpcode`).
pub async fn accept_trade_like_cpp<H: TradeCommitHostLikeCpp>(
    host: &mut H,
    state_index: u32,
    item_guid_generator: Arc<wow_core::ObjectGuidGenerator>,
) {
    let _ = item_guid_generator;
    let Some(snapshot) = host
        .trade_commit_cx_like_cpp()
        .accept_checks_like_cpp(state_index)
    else {
        return;
    };

    let Some(own_fence) = host.begin_trade_money_fence_like_cpp().await else {
        host.trade_commit_cx_like_cpp()
            .abandon_accept_process_like_cpp();
        return;
    };
    // A world step waits for every session's pass, so this pass must not wait
    // for the partner's: hand the fence and the snapshot over and return.
    let partner_guid = snapshot.partner_guid;
    let (outcome_tx, outcome_rx) = tokio::sync::oneshot::channel();
    let request = TradeCommitRequestLikeCpp::new(
        snapshot.own_guid,
        TradeCommitParkedLikeCpp {
            money_fence: own_fence,
            money_tracker: host.trade_money_tracker_like_cpp(),
            snapshot: Box::new(snapshot.mirrored()),
            outcome_tx,
        },
    );
    host.trade_commit_cx_like_cpp()
        .hub
        .shared()
        .core
        .try_send_connected_player_command_like_cpp(
            partner_guid,
            SessionCommand::TradeCommitLikeCpp(request.clone()),
        );
    let pending = PendingTradeCommitLikeCpp {
        request,
        outcome_rx,
        deadline: std::time::Instant::now() + TRADE_PARK_TIMEOUT_LIKE_CPP,
    };
    if let Ok(slot) = host
        .trade_commit_cx_like_cpp()
        .social
        .pending_trade_commit_like_cpp
        .get_mut()
    {
        *slot = Some(pending);
    }
}

/// A coordinator's exchange handed to its partner (#38).
pub struct PendingTradeCommitLikeCpp {
    request: TradeCommitRequestLikeCpp,
    outcome_rx: tokio::sync::oneshot::Receiver<TradeSideOutcomeLikeCpp>,
    deadline: std::time::Instant,
}

/// Whether this session handed an exchange over and waits for its outcome.
/// Like C++, where `HandleAcceptTradeOpcode` returns only after the swap, the
/// session dispatches none of its own packets meanwhile.
#[must_use]
pub fn trade_commit_pending_like_cpp(social: &crate::SessionSocialLimits) -> bool {
    social
        .pending_trade_commit_like_cpp
        .lock()
        .is_ok_and(|pending| pending.is_some())
}

/// The coordinator's second half, run at the head of each pass while an
/// exchange is pending. It never waits: the outcome is taken when the
/// executor's worker has sent it, and a handover nobody claimed by the
/// deadline is revoked.
pub async fn continue_pending_trade_commit_like_cpp<H: TradeCommitHostLikeCpp>(
    host: &mut H,
    item_guid_generator: Arc<wow_core::ObjectGuidGenerator>,
) {
    let own_tracker = host.trade_money_tracker_like_cpp();
    let outcome = {
        let cx = host.trade_commit_cx_like_cpp();
        let Ok(slot) = cx.social.pending_trade_commit_like_cpp.get_mut() else {
            return;
        };
        let Some(pending) = slot.as_mut() else {
            return;
        };
        match pending.outcome_rx.try_recv() {
            Ok(outcome) => {
                *slot = None;
                outcome
            }
            Err(tokio::sync::oneshot::error::TryRecvError::Closed) => {
                *slot = None;
                // No outcome was sent. Before a COMMIT attempt nothing was
                // persisted; after one the worker's guard already marked this
                // session's tracker, and the session must not keep playing.
                if own_tracker.is_indeterminate_like_cpp() {
                    TradeSideOutcomeLikeCpp::Unknown {
                        reason:
                            "player trade worker ended without an outcome after its COMMIT attempt"
                                .to_owned(),
                    }
                } else {
                    aborted_side_like_cpp()
                }
            }
            Err(tokio::sync::oneshot::error::TryRecvError::Empty) => {
                if std::time::Instant::now() < pending.deadline {
                    return;
                }
                // Revoking returns the fence; a claimed handover always ends
                // with an outcome, so keep waiting for it.
                let Some(handover) = pending.request.claim() else {
                    return;
                };
                drop(handover);
                *slot = None;
                drop(cx);
                host.trade_commit_cx_like_cpp()
                    .abandon_accept_process_like_cpp();
                return;
            }
        }
    };
    let rolled_back = matches!(outcome, TradeSideOutcomeLikeCpp::Aborted { .. });
    apply_trade_side_outcome_like_cpp(host, outcome, item_guid_generator).await;
    if rolled_back {
        host.trade_commit_cx_like_cpp()
            .abandon_accept_process_like_cpp();
    }
}

/// The partner half (`SessionCommand::TradeCommitLikeCpp`): claim the
/// coordinator's handover, take this session's fence, then plan, persist and
/// apply the exchange. This pass waits only for the detached worker, which
/// depends on no session pass.
pub async fn park_for_trade_commit_like_cpp<H: TradeCommitHostLikeCpp>(
    host: &mut H,
    request: TradeCommitRequestLikeCpp,
    item_guid_generator: Arc<wow_core::ObjectGuidGenerator>,
) {
    let Some(mut coordinator) = request.claim() else {
        return;
    };
    let snapshot = match std::mem::replace(&mut coordinator.snapshot, Box::new(()))
        .downcast::<TradeCommitSnapshotLikeCpp>()
    {
        Ok(snapshot) => *snapshot,
        Err(_) => {
            let _ = coordinator.outcome_tx.send(aborted_side_like_cpp());
            return;
        }
    };
    let Some(own_fence) = host.begin_trade_money_fence_like_cpp().await else {
        let _ = coordinator.outcome_tx.send(aborted_side_like_cpp());
        return;
    };

    let plan = match host
        .trade_commit_cx_like_cpp()
        .plan_trade_commit_like_cpp(snapshot)
    {
        Ok(plan) => plan,
        Err(()) => {
            let _ = coordinator.outcome_tx.send(aborted_side_like_cpp());
            return;
        }
    };
    let Some(port) = host.player_trade_persistence_port_like_cpp() else {
        let _ = coordinator.outcome_tx.send(aborted_side_like_cpp());
        drop(own_fence);
        host.trade_commit_cx_like_cpp()
            .abandon_accept_process_like_cpp();
        return;
    };
    let target = host
        .trade_commit_cx_like_cpp()
        .hub
        .shared()
        .core
        .trade_commit_target_like_cpp();
    let Some(target) = target else {
        let _ = coordinator.outcome_tx.send(aborted_side_like_cpp());
        host.trade_commit_cx_like_cpp()
            .abandon_accept_process_like_cpp();
        return;
    };
    let worker = tokio::spawn(run_trade_commit_worker_like_cpp(
        port,
        move |plan| apply_committed_trade_on_target_like_cpp(&target, plan),
        plan,
        own_fence,
        host.trade_money_tracker_like_cpp(),
        coordinator,
    ));
    let outcome = worker
        .await
        .unwrap_or_else(|_| TradeSideOutcomeLikeCpp::Unknown {
            reason: "player trade worker terminated".to_owned(),
        });
    let rolled_back = matches!(outcome, TradeSideOutcomeLikeCpp::Aborted { .. });
    apply_trade_side_outcome_like_cpp(host, outcome, item_guid_generator).await;
    if rolled_back {
        // Nothing changed: the trade stays open with both acceptances reset.
        host.trade_commit_cx_like_cpp()
            .abandon_accept_process_like_cpp();
    }
}

async fn apply_trade_side_outcome_like_cpp<H: TradeCommitHostLikeCpp>(
    host: &mut H,
    outcome: TradeSideOutcomeLikeCpp,
    item_guid_generator: Arc<wow_core::ObjectGuidGenerator>,
) {
    match outcome {
        TradeSideOutcomeLikeCpp::Committed(side) => {
            host.publish_trade_side_like_cpp(side, item_guid_generator)
                .await;
        }
        TradeSideOutcomeLikeCpp::Aborted { packets } => {
            let cx = host.trade_commit_cx_like_cpp();
            for packet in packets {
                cx.hub.shared().core.send_raw_packet(&packet);
            }
        }
        TradeSideOutcomeLikeCpp::Unknown { reason } => host.quarantine_trade_like_cpp(&reason),
    }
}

fn apply_committed_trade_on_target_like_cpp(
    target: &TradeCommitTargetLikeCpp,
    plan: &TradeCommitPlanLikeCpp,
) -> Option<(TradeSidePublicationLikeCpp, TradeSidePublicationLikeCpp)> {
    let snapshot = &plan.snapshot;
    target
        .with_pair_like_cpp(snapshot.partner_guid, |pair| {
            // `MoveItemFromInventory` for both sides first
            // (`TradeHandler.cpp:470-482`).
            let own_taken = pair.own(|own| take_items_like_cpp(own, &snapshot.own_items))?;
            let partner_taken =
                pair.partner(|partner| take_items_like_cpp(partner, &snapshot.partner_items))?;
            let complete = status_bytes(
                TradeStatus::status_only_like_cpp(TRADE_STATUS_COMPLETE_LIKE_CPP),
                snapshot.same_bnet,
            );
            let own_money_after = money_after_like_cpp(
                plan.own_money_before,
                snapshot.own_offer,
                snapshot.partner_offer,
            );
            let partner_money_after = money_after_like_cpp(
                plan.partner_money_before,
                snapshot.partner_offer,
                snapshot.own_offer,
            );
            let mut own_removed = removed_positions(&own_taken);
            let mut partner_removed = removed_positions(&partner_taken);
            let (own_stored, mut own_merged) = pair.own(|own| {
                let res = store_items_like_cpp(own, &partner_taken, &plan.own_receives);
                own.set_money(own_money_after);
                res
            })?;
            let (partner_stored, mut partner_merged) = pair.partner(|partner| {
                let res = store_items_like_cpp(partner, &own_taken, &plan.partner_receives);
                partner.set_money(partner_money_after);
                res
            })?;

            // C++ `TradeHandler.cpp:514-518`: cast proposed trade spells on the
            // partner's non-traded slot after item/money exchange and before
            // clearing `m_trade` and sending `TRADE_STATUS_COMPLETE`.
            let mut own_extra_packets = Vec::new();
            let mut partner_extra_packets = Vec::new();
            if let Some(own_spell) = snapshot.own_spell.as_ref()
                && let Some((target_item_id, target_item_update)) = pair
                    .partner(|partner| apply_trade_spell_target_owner_like_cpp(partner, own_spell))
                && let Some((map_id, instance_id, removed, merged)) =
                    pair.own(|own| apply_trade_spell_caster_like_cpp(own, own_spell))
            {
                if let Some(removed) = removed {
                    own_removed.push(removed);
                }
                if let Some(merged) = merged {
                    own_merged.push(merged);
                }
                let (caster_pkts, target_pkts) = build_trade_spell_packets_like_cpp(
                    own_spell,
                    target_item_id,
                    map_id,
                    instance_id,
                    target_item_update,
                );
                own_extra_packets.extend(caster_pkts);
                partner_extra_packets.extend(target_pkts);
            }
            if let Some(partner_spell) = snapshot.partner_spell.as_ref()
                && let Some((target_item_id, target_item_update)) =
                    pair.own(|own| apply_trade_spell_target_owner_like_cpp(own, partner_spell))
                && let Some((map_id, instance_id, removed, merged)) = pair
                    .partner(|partner| apply_trade_spell_caster_like_cpp(partner, partner_spell))
            {
                if let Some(removed) = removed {
                    partner_removed.push(removed);
                }
                if let Some(merged) = merged {
                    partner_merged.push(merged);
                }
                let (caster_pkts, target_pkts) = build_trade_spell_packets_like_cpp(
                    partner_spell,
                    target_item_id,
                    map_id,
                    instance_id,
                    target_item_update,
                );
                partner_extra_packets.extend(caster_pkts);
                own_extra_packets.extend(target_pkts);
            }

            let _ = pair.own(|own| own.clear_trade_like_cpp());
            let _ = pair.partner(|partner| partner.clear_trade_like_cpp());

            let own_side = TradeSidePublicationLikeCpp {
                removed: own_removed,
                stored: own_stored,
                merged: own_merged,
                money_before: plan.own_money_before,
                money_after: own_money_after,
                extra_packets: own_extra_packets,
                complete_packet: complete.clone(),
            };
            let partner_side = TradeSidePublicationLikeCpp {
                removed: partner_removed,
                stored: partner_stored,
                merged: partner_merged,
                money_before: plan.partner_money_before,
                money_after: partner_money_after,
                extra_packets: partner_extra_packets,
                complete_packet: complete.clone(),
            };
            Some((own_side, partner_side))
        })
        .flatten()
}

fn removed_positions(taken: &[TradeTakenItemLikeCpp]) -> Vec<(ObjectGuid, u8, u8)> {
    taken
        .iter()
        .map(|taken| (taken.item.object().guid(), taken.bag, taken.slot))
        .collect()
}

fn take_items_like_cpp(giver: &mut Player, items: &[ObjectGuid]) -> Vec<TradeTakenItemLikeCpp> {
    let giver_guid = giver.guid();
    items
        .iter()
        .filter_map(|guid| {
            let mut taken = giver.trade_take_item_like_cpp(*guid)?;
            // `myItems[i]->SetGiftCreator(_player->GetGUID())`.
            taken.item.set_gift_creator(giver_guid);
            Some(taken)
        })
        .collect()
}

fn store_items_like_cpp(
    receiver: &mut Player,
    incoming: &[TradeTakenItemLikeCpp],
    plans: &[TradeStorePlanLikeCpp],
) -> (Vec<Item>, Vec<(ObjectGuid, u32)>) {
    let mut stored = Vec::new();
    let mut merged = Vec::new();
    for plan in plans {
        let Some(taken) = incoming
            .iter()
            .find(|taken| taken.item.object().guid() == plan.item_guid)
        else {
            continue;
        };
        for action in &plan.actions {
            match *action {
                TradeStoreActionLikeCpp::Merge {
                    target_guid,
                    new_count,
                    ..
                } => {
                    if receiver.trade_set_stack_count_like_cpp(target_guid, new_count) {
                        merged.push((target_guid, new_count));
                    }
                }
                TradeStoreActionLikeCpp::Store { bag, slot, count } => {
                    let mut item = taken.item.clone();
                    item.set_count(count);
                    let record = taken.record.clone();
                    let db_guid = record
                        .as_ref()
                        .map_or(item_db_guid(plan.item_guid), |record| record.db_guid);
                    let inventory_type = record.and_then(|record| record.inventory_type);
                    if receiver.trade_store_item_like_cpp(item, db_guid, inventory_type, bag, slot)
                        && let Some(item) = receiver.trade_item_at_like_cpp(bag, slot)
                    {
                        stored.push(item.clone());
                    }
                }
            }
        }
    }
    (stored, merged)
}

/// Test hook: move the pending handover's revoke deadline to now.
#[cfg(any(test, feature = "test-fixtures"))]
pub fn expire_pending_trade_commit_for_test_like_cpp(social: &mut crate::SessionSocialLimits) {
    if let Ok(Some(pending)) = social
        .pending_trade_commit_like_cpp
        .get_mut()
        .map(Option::as_mut)
    {
        pending.deadline = std::time::Instant::now();
    }
}

/// Test hook: the coordinator's session goes away with its exchange handed
/// over (disconnect or a cancelled pass future drops the pending state).
#[cfg(any(test, feature = "test-fixtures"))]
pub fn drop_pending_trade_commit_for_test_like_cpp(social: &mut crate::SessionSocialLimits) {
    if let Ok(slot) = social.pending_trade_commit_like_cpp.get_mut() {
        *slot = None;
    }
}
