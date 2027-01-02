// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Vendor item purchase handler and transaction/publication flow.

use tracing::{debug, info, warn};
use wow_constants::{
    BuyResult, InventoryResult, ItemContext, ItemFieldFlags, ItemModifier, ItemVendorType,
};
use wow_core::ObjectGuid;
use wow_entities::{
    INVENTORY_SLOT_BAG_0, INVENTORY_SLOT_BAG_END, INVENTORY_SLOT_BAG_START, MAX_BAG_SIZE, NULL_BAG,
    PlayerInventoryItem as InventoryItem, SendNewItemDelivery, SendNewItemDisplayText,
    SendNewItemInstancePlan, SendNewItemModifier, SendNewItemPlan, item_can_go_into_bag,
};
use wow_packet::packets::misc::{BuyItem, BuySucceeded, SetCurrency};
use wow_packet::packets::update::ItemEnchantmentValuesUpdate;

use super::catalog::{
    item_turnin_persistence_rows_like_cpp, resolve_vendor_buy_item_by_cpp_slot,
    update_vendor_item_current_count, vendor_item_current_count_like_cpp,
};
use super::{PlayerConditionContextSourceLikeCpp, VendorSessionHostLikeCpp};
use crate::vendor::{
    VendorBuyTemplateBlock, VendorExtendedCostBlock, vendor_buy_coinage_update_like_cpp,
    vendor_buy_direct_inventory_destination, vendor_buy_direct_store_block_result,
    vendor_buy_extended_cost_block_result, vendor_buy_extended_cost_currency_costs,
    vendor_buy_extended_cost_item_costs, vendor_buy_muid_to_cpp_slot,
    vendor_buy_packet_quantity_to_cpp_count, vendor_buy_player_condition_block_result_like_cpp,
    vendor_buy_quantity_and_price, vendor_buy_required_reputation_block_result,
    vendor_buy_template_block_result, vendor_conditions_block_result, vendor_list_item_refundable,
    vendor_stored_new_item_flags_like_cpp,
};

/// Handle CMSG_BUY_ITEM — player buys an item from a vendor.
///
/// C++ refs: `HandleBuyItemOpcode` (`Handlers/ItemHandler.cpp:530-564`)
/// delegates to `Player::BuyItemFromVendorSlot` (`Player.cpp:22338+`).
pub async fn handle_buy_item_with_generator_like_cpp<H: VendorSessionHostLikeCpp>(
    host: &mut H,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    buy: BuyItem,
) {
    use wow_packet::packets::update::{ItemCreateData, UpdateObject};

    debug!(
        "BuyItem: item={} qty={} muid={} from {:?}",
        buy.item_id, buy.quantity, buy.muid, buy.vendor_guid
    );

    let player_guid = match host.player_guid() {
        Some(g) => g,
        None => return,
    };
    let map_id = host.core().player_map_id_like_cpp();
    let vendor_slot = match vendor_buy_muid_to_cpp_slot(buy.muid) {
        Some(slot) => slot,
        None => return,
    };

    // ── Get vendor NPC entry from creature GUID ──
    let vendor_entry = match host
        .core()
        .read_world_creature_like_cpp(buy.vendor_guid, |c| c.entry())
    {
        Some(entry) => entry,
        None => {
            warn!("BuyItem: vendor {:?} not in creatures", buy.vendor_guid);
            host.core().send_buy_error(
                BuyResult::DistanceTooFar,
                Some(buy.vendor_guid),
                buy.muid as u32,
            );
            return;
        }
    };

    let vendor_catalog = host.lifecycle().vendor_catalog_persistence_port_like_cpp();

    let condition_store = host.hub_ref().catalogs.condition_store().cloned();
    let player_condition_store = host.hub_ref().catalogs.player_condition_store().cloned();
    let Some(player_condition_context) = host.represented_player_condition_context_like_cpp()
    else {
        return;
    };
    if let Some(store) = condition_store.as_ref() {
        let Some(player_unit_snapshot) = host.hub_ref().condition_player_unit_snapshot_like_cpp()
        else {
            host.core().send_buy_error(
                BuyResult::CantFindItem,
                Some(buy.vendor_guid),
                buy.item_id as u32,
            );
            return;
        };
        let player_condition_object = host.hub_ref().build_condition_player_object_like_cpp();
        let vendor_condition_object =
            host.build_condition_creature_object_like_cpp(buy.vendor_guid);
        let (vendor_object, vendor_unit_snapshot) = vendor_condition_object
            .as_ref()
            .map(|(object, snapshot)| (Some(object), Some(*snapshot)))
            .unwrap_or((None, None));
        if !wow_conditions::is_vendor_item_conditions_with_snapshots_like_cpp(
            store.as_ref(),
            vendor_entry,
            buy.item_id as u32,
            player_condition_object.as_ref(),
            vendor_object,
            player_unit_snapshot,
            host.hub_ref().condition_player_snapshot_like_cpp(),
            vendor_unit_snapshot,
            player_condition_store.as_deref(),
            player_condition_context.as_context(host),
        ) {
            warn!(
                "BuyItem: conditions not met for creature entry {} item {}",
                vendor_entry, buy.item_id
            );
            host.core().send_buy_error(
                BuyResult::CantFindItem,
                Some(buy.vendor_guid),
                buy.item_id as u32,
            );
            return;
        }
    }

    if buy.item_type == ItemVendorType::Currency as i32 {
        super::buy_currency::handle_buy_currency_from_vendor_like_cpp(
            host,
            player_guid,
            map_id,
            vendor_entry,
            vendor_slot,
            vendor_catalog,
            player_condition_store,
            &player_condition_context,
            &buy,
        )
        .await;
        return;
    }

    if buy.item_type != ItemVendorType::Item as i32 {
        warn!("BuyItem: unsupported item type {}", buy.item_type);
        return;
    }

    // ── Validate: player alive ──
    let quantity = vendor_buy_packet_quantity_to_cpp_count(buy.quantity);
    let (mut store_bag, store_slot) =
        match vendor_buy_direct_inventory_destination(player_guid, &buy) {
            Some(destination) => destination,
            None => {
                warn!(
                    "BuyItem: rejected slot {} above C++ MAX_BAG_SIZE {}",
                    buy.slot, MAX_BAG_SIZE
                );
                return;
            }
        };
    // Resolve explicit equipped bag GUID (`30..34`) when the player drags a vendor
    // item directly into an equipped bag slot (`Player::BuyItemFromVendorSlot`).
    if store_bag == NULL_BAG && !buy.container_guid.is_empty() && buy.container_guid != player_guid
    {
        let (state, hub) = host.split_inventory_ref();
        if let Some(bag_slot) = (INVENTORY_SLOT_BAG_START..INVENTORY_SLOT_BAG_END).find(|&bag| {
            state
                .resolved_inventory_item_like_cpp(hub, bag)
                .is_some_and(|item| item.guid == buy.container_guid)
        }) {
            store_bag = bag_slot;
        }
    }

    let vendor_trade_port = match host.lifecycle().vendor_trade_persistence_port_like_cpp() {
        Some(port) => port,
        None => return,
    };

    let vendor_item = match resolve_vendor_buy_item_by_cpp_slot(
        host,
        vendor_catalog.as_deref(),
        vendor_entry,
        vendor_slot,
        buy.item_id as u32,
    )
    .await
    {
        Some(item) if item.item_type == ItemVendorType::Item as i32 => item,
        _ => {
            warn!(
                "BuyItem: vendor slot {} item {} not found for vendor {}",
                vendor_slot, buy.item_id, vendor_entry
            );
            host.core().send_buy_error(
                BuyResult::CantFindItem,
                Some(buy.vendor_guid),
                buy.muid as u32,
            );
            return;
        }
    };
    let sparse_template = host
        .hub_ref()
        .catalogs
        .item_stats_store()
        .and_then(|store| store.sparse_template(buy.item_id as u32));
    let allowable_class = sparse_template.map(|template| template.allowable_class);
    let bonding = sparse_template.map(|template| template.bonding);
    let flags2 = sparse_template.map(|template| template.flags[1]);
    let required_reputation_faction =
        sparse_template.map(|template| template.required_reputation_faction);
    let required_reputation_rank =
        sparse_template.map(|template| template.required_reputation_rank);
    if let Some(block) = vendor_buy_template_block_result(
        allowable_class,
        bonding,
        flags2,
        host.hub_ref().player_class_like_cpp(),
        host.hub_ref().player_race_like_cpp(),
        host.core().security > 0,
    ) {
        match block {
            VendorBuyTemplateBlock::BuyError(result) => {
                host.core().send_buy_error(result, None, buy.item_id as u32);
            }
            VendorBuyTemplateBlock::Silent => {}
        }
        return;
    }
    if condition_store.is_none()
        && let Some(result) = vendor_conditions_block_result(vendor_item.has_vendor_conditions)
    {
        host.core()
            .send_buy_error(result, Some(buy.vendor_guid), buy.item_id as u32);
        return;
    }
    if let Some(result) = vendor_buy_player_condition_block_result_like_cpp(
        vendor_item.player_condition_id,
        player_condition_store.as_deref(),
        player_condition_context.as_context(host),
    ) {
        host.core().send_equip_error(result, None, None, 0, 0);
        return;
    }
    let vendor_current_count = vendor_item_current_count_like_cpp(
        host,
        buy.vendor_guid,
        vendor_item.item_id,
        vendor_item.max_count,
        vendor_item.incr_time,
        vendor_item.buy_count,
    );
    if vendor_item.max_count != 0 && vendor_current_count < quantity {
        host.core().send_buy_error(
            BuyResult::ItemAlreadySold,
            Some(buy.vendor_guid),
            buy.muid as u32,
        );
        return;
    }
    // C++ `Player::BuyItemFromVendorSlot` (`Player.cpp:22423`): resolve the player's
    // real reputation rank for `RequiredReputationFaction` (`Player::GetReputationRank`).
    let player_reputation_rank = if let Some(faction_id) = required_reputation_faction
        && faction_id != 0
    {
        let (state, hub) = host.split_inventory_ref();
        state
            .represented_item_reputation_rank_like_cpp(hub, u32::from(faction_id))
            .map(|rank| rank as i32)
            .unwrap_or(-1)
    } else {
        0
    };
    if let Some(result) = vendor_buy_required_reputation_block_result(
        required_reputation_faction,
        required_reputation_rank,
        player_reputation_rank,
    ) {
        host.core()
            .send_buy_error(result, Some(buy.vendor_guid), buy.item_id as u32);
        return;
    }
    if let Some(result) = vendor_buy_extended_cost_block_result(
        host.hub_ref()
            .catalogs
            .item_extended_cost_store()
            .map(|store| store.as_ref()),
        host.hub_ref()
            .catalogs
            .currency_types_store()
            .map(|store| store.as_ref()),
        |item_id, amount| {
            let (state, hub) = host.split_inventory_ref();
            state.has_item_count_direct_inventory(hub, item_id, amount)
        },
        |currency_id, amount| host.has_currency(currency_id, amount),
        true,
        vendor_item.extended_cost,
        vendor_item.buy_count,
        quantity,
    ) {
        match result {
            VendorExtendedCostBlock::Equip(result) => {
                host.core().send_equip_error(result, None, None, 0, 0);
            }
            VendorExtendedCostBlock::Buy(result) => {
                host.core()
                    .send_buy_error(result, Some(buy.vendor_guid), buy.item_id as u32);
            }
            VendorExtendedCostBlock::Silent => {}
        }
        return;
    }
    let extended_cost_item_costs = match vendor_buy_extended_cost_item_costs(
        host.hub_ref()
            .catalogs
            .item_extended_cost_store()
            .map(|store| store.as_ref()),
        vendor_item.extended_cost,
        vendor_item.buy_count,
        quantity,
    ) {
        Ok(costs) => costs,
        Err(result) => {
            host.core().send_equip_error(result, None, None, 0, 0);
            return;
        }
    };
    let extended_cost_currency_costs = match vendor_buy_extended_cost_currency_costs(
        host.hub_ref()
            .catalogs
            .item_extended_cost_store()
            .map(|store| store.as_ref()),
        vendor_item.extended_cost,
        vendor_item.buy_count,
        quantity,
    ) {
        Ok(costs) => costs,
        Err(result) => {
            host.core().send_equip_error(result, None, None, 0, 0);
            return;
        }
    };
    if let Some(result) = vendor_buy_direct_store_block_result(store_bag, store_slot, quantity) {
        host.core().send_equip_error(result, None, None, 0, 0);
        return;
    }

    let (quantity, buy_price): (u32, u64) =
        vendor_buy_quantity_and_price(vendor_item.buy_price, vendor_item.buy_count, quantity);
    let max_durability = vendor_item.max_durability;
    let refund_template = host
        .hub_ref()
        .catalogs
        .item_storage_template(buy.item_id as u32);
    let creates_refund_metadata = vendor_list_item_refundable(
        refund_template.as_ref().map(|template| template.flags),
        refund_template
            .as_ref()
            .map(|template| template.max_stack_size),
        vendor_item.extended_cost as i32,
    );

    // ── Check gold ──
    let Some(admission_money) = host.resolved_player_money_like_cpp() else {
        return;
    };
    if admission_money < buy_price {
        host.core().send_buy_error(
            BuyResult::NotEnoughtMoney,
            Some(buy.vendor_guid),
            buy.muid as u32,
        );
        return;
    }

    let (store_result, _, _) = match host.plan_store_new_direct_inventory_item_at(
        buy.item_id as u32,
        quantity,
        store_bag,
        store_slot,
    ) {
        Some(plan) => plan,
        None => {
            host.core().send_buy_error(
                BuyResult::CantFindItem,
                Some(buy.vendor_guid),
                buy.muid as u32,
            );
            return;
        }
    };
    if store_result != InventoryResult::Ok {
        host.core().send_equip_error(store_result, None, None, 0, 0);
        return;
    }
    let quest_log_item_id = host
        .quest_source_item_quest_log_item_id_like_cpp(buy.item_id as u32)
        .await;

    let Some(money_persistence) = host
        .begin_exclusive_player_money_persistence_like_cpp()
        .await
    else {
        return;
    };
    // Re-validate vendor stock, player money, and destination inventory plan
    // after acquiring the exclusive persistence guard to prevent TOCTOU races
    // across `.await` (D-H11).
    if vendor_item.max_count != 0 {
        let vendor_current_count = vendor_item_current_count_like_cpp(
            host,
            buy.vendor_guid,
            vendor_item.item_id,
            vendor_item.max_count,
            vendor_item.incr_time,
            vendor_item.buy_count,
        );
        if vendor_current_count < quantity {
            host.core().send_buy_error(
                BuyResult::ItemAlreadySold,
                Some(buy.vendor_guid),
                buy.muid as u32,
            );
            return;
        }
    }
    let Some(old_gold) = host.resolved_player_money_like_cpp() else {
        return;
    };
    let Some(new_gold) = old_gold.checked_sub(buy_price) else {
        host.core().send_buy_error(
            BuyResult::NotEnoughtMoney,
            Some(buy.vendor_guid),
            buy.muid as u32,
        );
        return;
    };
    let (store_result, store_dest, _) = match host.plan_store_new_direct_inventory_item_at(
        buy.item_id as u32,
        quantity,
        store_bag,
        store_slot,
    ) {
        Some(plan) => plan,
        None => {
            host.core().send_buy_error(
                BuyResult::CantFindItem,
                Some(buy.vendor_guid),
                buy.muid as u32,
            );
            return;
        }
    };
    if store_result != InventoryResult::Ok {
        host.core().send_equip_error(store_result, None, None, 0, 0);
        return;
    }
    #[derive(Clone, Copy)]
    struct PlannedPurchasedStack {
        bag: u8,
        slot: u8,
        db_guid: u64,
        item_guid: ObjectGuid,
        count: u32,
        item_flags: u32,
        contained_in: ObjectGuid,
    }

    let new_item_count = {
        let (state, hub) = host.split_inventory_ref();
        store_dest
            .iter()
            .filter(|dest| {
                let bag = (dest.pos >> 8) as u8;
                let slot = (dest.pos & 0x00FF) as u8;
                state.get_inventory_item_by_pos(hub, bag, slot).is_none()
            })
            .count()
    };
    let Some(allocated_new_item_guids) = host
        .core()
        .allocate_item_instance_guids_with_generator_like_cpp(item_guid_generator, new_item_count)
    else {
        warn!(
            count = new_item_count,
            "BuyItem: process-wide item GUID allocator is unavailable"
        );
        host.core().send_buy_error(
            BuyResult::CantFindItem,
            Some(buy.vendor_guid),
            buy.muid as u32,
        );
        return;
    };
    let mut allocated_new_item_guids = allocated_new_item_guids.into_iter();

    let mut existing_updates = Vec::new();
    let mut new_stacks = Vec::<PlannedPurchasedStack>::new();
    let mut persistence_new_stacks = Vec::new();
    for dest in &store_dest {
        let bag = (dest.pos >> 8) as u8;
        let slot = (dest.pos & 0x00FF) as u8;
        let (bag_db_guid, contained_in) = if bag == INVENTORY_SLOT_BAG_0 {
            (0u64, player_guid)
        } else if (INVENTORY_SLOT_BAG_START..INVENTORY_SLOT_BAG_END).contains(&bag) {
            let resolved_bag = {
                let (state, hub) = host.split_inventory_ref();
                state
                    .resolved_inventory_item_like_cpp(hub, bag)
                    .and_then(|bag_item| {
                        let bag_template = hub.catalogs.item_storage_template(bag_item.entry_id)?;
                        if slot >= bag_template.container_slots {
                            return None;
                        }
                        if let Some(proto) = refund_template.as_ref()
                            && !item_can_go_into_bag(proto, &bag_template)
                        {
                            return None;
                        }
                        Some((bag_item.db_guid, bag_item.guid))
                    })
            };
            let Some(resolved) = resolved_bag else {
                warn!("BuyItem: invalid equipped bag destination ({bag}, {slot})");
                host.core()
                    .send_equip_error(InventoryResult::WrongBagType, None, None, 0, 0);
                return;
            };
            resolved
        } else {
            warn!("BuyItem: direct inventory plan produced unsupported bag {bag}");
            host.core()
                .send_equip_error(InventoryResult::WrongBagType, None, None, 0, 0);
            return;
        };

        if let Some(inv_item) = {
            let (state, hub) = host.split_inventory_ref();
            state.get_inventory_item_by_pos(hub, bag, slot)
        } {
            let Some(existing_item) = ({
                let (state, hub) = host.split_inventory_ref();
                state.resolved_inventory_item_object_like_cpp(hub, inv_item.guid)
            }) else {
                warn!("BuyItem: missing runtime item object for ({bag}, {slot})");
                host.core().send_buy_error(
                    BuyResult::CantFindItem,
                    Some(buy.vendor_guid),
                    buy.muid as u32,
                );
                return;
            };
            let new_count = existing_item.count().saturating_add(dest.count);
            existing_updates.push((slot, inv_item.guid, inv_item.db_guid, new_count));
        } else {
            let Some((db_guid, item_guid)) = allocated_new_item_guids.next() else {
                warn!("BuyItem: preallocated item GUID count did not match store plan");
                host.core().send_buy_error(
                    BuyResult::CantFindItem,
                    Some(buy.vendor_guid),
                    buy.muid as u32,
                );
                return;
            };

            let item_flags =
                vendor_stored_new_item_flags_like_cpp(refund_template.as_ref(), bag, slot);
            persistence_new_stacks.push(wow_persistence::VendorPurchasedStackPersistenceLikeCpp {
                item_guid: db_guid,
                item_entry: buy.item_id as u32,
                owner_guid: player_guid.counter() as u64,
                count: dest.count,
                durability: max_durability,
                flags: item_flags,
                random_properties_id: 0,
                property_seed: 0,
                context: ItemContext::Vendor as u8,
                bag_guid: bag_db_guid,
                inventory_slot: slot,
            });

            new_stacks.push(PlannedPurchasedStack {
                bag,
                slot,
                db_guid,
                item_guid,
                count: dest.count,
                item_flags,
                contained_in,
            });
        }
    }
    let refund_item_db_guid = creates_refund_metadata
        .then(|| {
            new_stacks.last_mut().map(|stack| {
                stack.item_flags |= ItemFieldFlags::REFUNDABLE.bits();
                (stack.db_guid, stack.item_flags)
            })
        })
        .flatten();
    let mut item_turnin_changes = Vec::new();
    for &(item_id, amount) in &extended_cost_item_costs {
        let Some(mut changes) = ({
            let (state, hub) = host.split_inventory_ref();
            state.plan_destroy_item_count_direct_inventory(hub, item_id, amount)
        }) else {
            host.core()
                .send_equip_error(InventoryResult::VendorMissingTurnins, None, None, 0, 0);
            return;
        };
        item_turnin_changes.append(&mut changes);
    }
    let Some(mut planned_currencies) = ({
        let (state, hub) = host.split_inventory_ref();
        state.player_currencies_like_cpp(hub)
    }) else {
        return;
    };
    for &(currency_id, amount) in &extended_cost_currency_costs {
        if i32::try_from(amount).is_err()
            || !wow_entities::plan_remove_currency_like_cpp(
                &mut planned_currencies,
                currency_id,
                amount,
            )
        {
            host.core()
                .send_equip_error(InventoryResult::VendorMissingTurnins, None, None, 0, 0);
            return;
        }
    }
    let currency_save = host
        .hub_ref()
        .catalogs
        .plan_player_currency_save_like_cpp(player_guid.counter() as u64, &mut planned_currencies);
    let persistence_request = wow_persistence::VendorTradePersistenceRequestLikeCpp::ItemPurchase(
        wow_persistence::VendorItemPurchasePersistenceLikeCpp {
            player_guid: player_guid.counter() as u64,
            money_before: old_gold,
            money_after: new_gold,
            existing_stacks: existing_updates
                .iter()
                .map(|&(_, _, item_guid, new_count)| {
                    wow_persistence::VendorExistingStackPersistenceLikeCpp {
                        item_guid,
                        new_count,
                    }
                })
                .collect(),
            new_stacks: persistence_new_stacks,
            refund_metadata: refund_item_db_guid.map(|(item_guid, flags_after)| {
                wow_persistence::VendorRefundMetadataPersistenceLikeCpp {
                    item_guid,
                    player_guid: player_guid.counter() as u64,
                    paid_money: buy_price,
                    paid_extended_cost: vendor_item.extended_cost as u16,
                    flags_after,
                }
            }),
            item_turnins: item_turnin_persistence_rows_like_cpp(player_guid, &item_turnin_changes),
            currency_save,
        },
    );
    let Some(money_persistence) = host
        .await_exclusive_player_money_transaction_outcome_like_cpp(
            money_persistence,
            vendor_trade_port.persist_vendor_trade_like_cpp(persistence_request),
            old_gold,
            new_gold,
            "vendor item purchase",
        )
        .await
    else {
        warn!("BuyItem: store transaction did not commit");
        host.core().send_buy_error(
            BuyResult::CantFindItem,
            Some(buy.vendor_guid),
            buy.muid as u32,
        );
        return;
    };

    // The SQL transaction also owns the turn-ins, returned inventory
    // stacks, currencies and refund metadata. Publish all of that runtime
    // state synchronously before reopening payout admission; cancelling
    // the handler after COMMIT must not leave runtime at the pre-buy state.
    if !host.stage_player_money_change_like_cpp(old_gold, new_gold) {
        host.core_mut()
            .kick("canonical Player money owner became unavailable after vendor purchase COMMIT");
        return;
    }
    host.apply_item_turnin_changes(player_guid, map_id, &item_turnin_changes);
    if !({
        let (state, mut hub) = host.split_inventory_mut();
        state.set_player_currencies_like_cpp(&mut hub, planned_currencies)
    }) {
        host.core_mut()
            .kick("canonical Player currency owner became unavailable after vendor COMMIT");
        return;
    }
    for &(_, item_guid, _, new_count) in &existing_updates {
        let _ = {
            let (state, mut hub) = host.split_inventory_mut();
            state.apply_inventory_item_object_updates_like_cpp(
                &mut hub,
                item_guid,
                &[wow_entities::ItemObjectUpdateLikeCpp::SetCount(new_count)],
            )
        };
    }

    let inv_type = host
        .hub_ref()
        .item_template_inventory_type(buy.item_id as u32);
    let mut collection_updates = Vec::new();
    for stack in &new_stacks {
        let mut item_object = host.make_inventory_item_object(
            stack.item_guid,
            buy.item_id as u32,
            player_guid,
            stack.count,
            max_durability,
            ItemContext::Vendor,
            stack.slot,
        );
        item_object.replace_all_item_flags(ItemFieldFlags::from_bits_retain(stack.item_flags));
        if refund_item_db_guid.is_some_and(|(refund_db_guid, _)| refund_db_guid == stack.db_guid) {
            item_object.set_refund_recipient(player_guid);
            item_object.set_paid_money(buy_price);
            item_object.set_paid_extended_cost(vendor_item.extended_cost as u32);
        }
        collection_updates.extend(host.on_item_added_to_collection_like_cpp(&item_object));
        let inv_item = InventoryItem {
            guid: stack.item_guid,
            entry_id: buy.item_id as u32,
            db_guid: stack.db_guid,
            inventory_type: inv_type,
        };
        if stack.bag == INVENTORY_SLOT_BAG_0 {
            host.insert_inventory_item_like_cpp(stack.slot, inv_item);
            let (state, mut hub) = host.split_inventory_mut();
            state.insert_inventory_item_object(&mut hub, item_object);
        } else {
            let (state, mut hub) = host.split_inventory_mut();
            let _ = state.apply_committed_new_inventory_item_at_like_cpp(
                &mut hub,
                stack.bag,
                stack.slot,
                inv_item,
                item_object,
            );
        }
    }

    let changed_slots: Vec<_> = new_stacks
        .iter()
        .filter(|stack| stack.bag == INVENTORY_SLOT_BAG_0)
        .map(|stack| (stack.slot, stack.item_guid))
        .collect();
    let Some(quantity_in_inventory) = ({
        let (state, hub) = host.split_inventory_ref();
        state.represented_non_bank_item_count_like_cpp(hub, buy.item_id as u32)
    }) else {
        return;
    };
    let purchased_item_plan = store_dest.last().and_then(|dest| {
        let bag = (dest.pos >> 8) as u8;
        let slot = (dest.pos & 0x00FF) as u8;
        let item_guid = ({
            let (state, hub) = host.split_inventory_ref();
            state.get_inventory_item_by_pos(hub, bag, slot)
        })?
        .guid;
        let item = ({
            let (state, hub) = host.split_inventory_ref();
            state.resolved_inventory_item_object_like_cpp(hub, item_guid)
        })?;
        let battle_pet_breed_data = item.get_modifier(ItemModifier::BattlePetBreedData);
        let modifications = item
            .data()
            .modifiers
            .iter()
            .enumerate()
            .filter_map(|(modifier_type, &value)| {
                (value != 0).then_some(SendNewItemModifier {
                    value: value as i32,
                    modifier_type: modifier_type as u8,
                })
            })
            .collect();
        Some(SendNewItemPlan {
            player_guid,
            item_guid,
            item_entry: item.object().entry(),
            item_instance: SendNewItemInstancePlan {
                item_id: item.object().entry(),
                random_properties_seed: item.data().property_seed,
                random_properties_id: item.data().random_properties_id,
                modifications,
            },
            slot: item.bag_slot(),
            slot_in_bag: if item.count() == quantity {
                i16::from(item.slot())
            } else {
                -1
            },
            quest_log_item_id,
            quantity,
            quantity_in_inventory,
            battle_pet_species_id: item.get_modifier(ItemModifier::BattlePetSpeciesId),
            battle_pet_breed_id: battle_pet_breed_data & 0x00FF_FFFF,
            battle_pet_breed_quality: ((battle_pet_breed_data >> 24) & 0xFF) as u8,
            battle_pet_level: item.get_modifier(ItemModifier::BattlePetLevel),
            pushed: true,
            created: false,
            display_text: SendNewItemDisplayText::Normal,
            dungeon_encounter_id: 0,
            is_encounter_loot: false,
            delivery: SendNewItemDelivery::Direct,
        })
    });
    let Some(purchased_item_plan) = purchased_item_plan else {
        // The durable purchase is already committed. Fail closed at the
        // packet boundary rather than fabricating an ItemPush GUID or
        // rolling runtime back out of sync with the database.
        warn!(
            item = buy.item_id,
            "BuyItem: committed item is missing from the published runtime inventory"
        );
        return;
    };
    let new_quantity = if vendor_item.max_count == 0 {
        -1
    } else {
        update_vendor_item_current_count(
            host,
            buy.vendor_guid,
            vendor_item.item_id,
            vendor_item.max_count,
            vendor_item.incr_time,
            vendor_item.buy_count,
            quantity,
        ) as i32
    };
    drop(money_persistence);

    host.drain_represented_quest_objective_progress_with_generator_like_cpp(item_guid_generator)
        .await;
    for &(currency_id, amount) in &extended_cost_currency_costs {
        let Some(quantity) = host
            .player_currency_quantity(currency_id)
            .and_then(|quantity| i32::try_from(quantity).ok())
        else {
            continue;
        };
        let Some(amount) = i32::try_from(amount).ok() else {
            continue;
        };
        host.send_packet(&SetCurrency::vendor_loss(
            currency_id as i32,
            quantity,
            amount,
        ));
    }

    info!(
        "BuyItem: player {:?} bought item {} across {} destination(s) for {} copper (remaining: {})",
        player_guid,
        buy.item_id,
        store_dest.len(),
        buy_price,
        new_gold
    );

    if !new_stacks.is_empty() {
        let item_creates = new_stacks
            .iter()
            .map(|stack| ItemCreateData {
                item_guid: stack.item_guid,
                entry_id: buy.item_id,
                owner_guid: player_guid,
                contained_in: stack.contained_in,
                stack_count: stack.count,
                dynamic_flags: stack.item_flags,
                durability: max_durability,
                max_durability,
                random_properties_seed: 0,
                random_properties_id: 0,
                enchantments: [ItemEnchantmentValuesUpdate::default(); 13],
                gems: Vec::new(),
                context: ItemContext::Vendor as u8,
                container_slots: 0,
                container_item_guids: [ObjectGuid::EMPTY; 36],
            })
            .collect();
        host.send_packet(&UpdateObject::create_stored_items(item_creates, map_id));
    }

    for &(_, item_guid, _, new_count) in &existing_updates {
        host.send_packet(&UpdateObject::item_stack_count_update(
            item_guid, map_id, new_count,
        ));
    }

    // C++ `StoreNewItem` publishes item object changes on the instance
    // socket before `_StoreOrEquipNewItem` emits its two realm-routed
    // result packets. Preserve that physical cross-socket order.
    if !host
        .core()
        .wait_for_instance_send_before_realm_send_like_cpp()
        .await
    {
        host.sync_player_registry_state_like_cpp();
        host.core_mut()
            .kick("vendor socket ordering fence failed after durable item purchase");
        return;
    }
    host.core().send_packet_realm(&BuySucceeded {
        vendor_guid: buy.vendor_guid,
        muid: buy.muid,
        new_quantity,
        quantity_bought: quantity as i32,
    });
    host.send_new_item_plan(&purchased_item_plan);
    if !host
        .core()
        .wait_for_realm_send_before_instance_update_like_cpp()
        .await
    {
        host.sync_player_registry_state_like_cpp();
        host.core_mut()
            .kick("vendor socket ordering fence failed after durable item purchase");
        return;
    }

    host.send_player_values_update_from_entity_bridge(
        &changed_slots,
        &[],
        &[],
        &[],
        vendor_buy_coinage_update_like_cpp(buy_price, new_gold),
    );
    {
        let (state, hub) = host.split_inventory_ref();
        for stack in &new_stacks {
            if stack.bag != INVENTORY_SLOT_BAG_0 {
                state.send_bag_slot_values_update_like_cpp(hub, stack.bag, stack.slot);
            }
        }
    }
    for update in &collection_updates {
        host.core().send_player_values_update_like_cpp(update);
    }
    // C++ `Player::StoreNewItem` (`Player.cpp:11186`): fire `AcquireItem` (`36`) after
    // the realm->instance ordering fence and post-COMMIT publication.
    if purchased_item_plan.item_entry > 0 && purchased_item_plan.quantity > 0 {
        let _ = host
            .hub_ref()
            .update_achievement_criteria_with_asset_like_cpp(
                wow_world_core::session::CriteriaTypeLikeCpp::AcquireItem,
                purchased_item_plan.item_entry,
                u64::from(purchased_item_plan.quantity),
            );
    }
}
