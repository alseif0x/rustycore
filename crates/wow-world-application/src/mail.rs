// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Durable mail service (`MailDraftLikeCpp`, `MailSenderLikeCpp`) and all 8 C++
//! `MailHandler.cpp` client handlers (#37).
//!
//! C++ anchors (`/home/server/woltk-trinity-legacy`):
//! - `src/server/game/Mails/Mail.{h,cpp}` (`MailDraft::SendMailTo`,
//!   `MailDraft::SendReturnToSender`)
//! - `src/server/game/Handlers/MailHandler.cpp` (`CanOpenMailBox`,
//!   `HandleSendMail`, `HandleGetMailList`, `HandleMailMarkAsRead`,
//!   `HandleMailDelete`, `HandleMailReturnToSender`, `HandleMailTakeItem`,
//!   `HandleMailTakeMoney`, `HandleMailCreateTextItem`)

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use wow_constants::mail::{
    MAIL_BODY_ITEM_TEMPLATE_LIKE_CPP, MAIL_DAY_SECS_LIKE_CPP,
    MAIL_DEFAULT_DELIVERY_DELAY_SECS_LIKE_CPP, MAIL_EXPIRE_COD_SECS_LIKE_CPP,
    MAIL_EXPIRE_DEFAULT_SECS_LIKE_CPP, MAIL_LIST_MAX_DISPLAY_LIKE_CPP,
    MAIL_POSTAGE_COST_COPPER_LIKE_CPP, MAX_CLIENT_MAIL_ITEMS_LIKE_CPP,
    MAX_MAILBOX_CAPACITY_LIKE_CPP, mail_check_mask, mail_message_type, mail_response_result,
    mail_response_type, mail_state, mail_stationery,
};
use wow_constants::{
    InventoryResult, ItemBondingType, ItemContext, ItemFieldFlags, ItemFlags, NPCFlags1,
};
use wow_core::{GameTime, ObjectGuid};
use wow_entities::{
    GAMEOBJECT_TYPE_MAILBOX, INVENTORY_SLOT_BAG_0, Item, ItemCreateInfo, ItemLimitCategoryTemplate,
    ItemStorageTemplate, MAX_MONEY_AMOUNT, Player, PlayerMailItemRecord, PlayerMailRecord,
};
use wow_packet::packets::item::ItemInstance;
use wow_packet::packets::mail::{
    MailAttachedItem, MailCommandResult, MailCreateTextItem, MailDelete, MailGetList,
    MailItemEnchantData, MailItemGemData, MailListEntry, MailListResult, MailMarkAsRead,
    MailReturnToSender, MailTakeItem, MailTakeMoney, SendMail,
};
use wow_packet::packets::update::{ItemCreateData, ItemEnchantmentValuesUpdate, UpdateObject};
use wow_packet::{ClientPacket, WorldPacket};
use wow_persistence::{
    MailCreatedItemInstanceLikeCpp, MailInsertRowLikeCpp, MailPersistenceOutcomeLikeCpp,
    MailReturnPersistenceRequestLikeCpp, MailSendItemTransferLikeCpp,
    MailSendPersistenceRequestLikeCpp, MailStateUpdatePersistenceRequestLikeCpp,
    MailTakeItemPersistenceRequestLikeCpp, MailTakeMoneyPersistenceRequestLikeCpp,
    PlayerMailPersistencePortLikeCpp,
};
use wow_world_inventory::{
    TradeStoreActionLikeCpp, TradeStoreCatalogsLikeCpp, TradeStorePlanLikeCpp,
    plan_trade_receive_like_cpp,
};

mod handlers;
mod inbox_handlers;
mod take_handlers;

const MAX_MAIL_SUBJECT_LEN_LIKE_CPP: usize = 255;
const MAX_MAIL_BODY_LEN_LIKE_CPP: usize = 8000;
const EQUIPMENT_SLOT_END_LIKE_CPP: u8 = 19;
const INTERACTION_DISTANCE_MAILBOX_LIKE_CPP: f32 = 5.0;

static FALLBACK_MAIL_ID_SEQ_LIKE_CPP: AtomicU64 = AtomicU64::new(1);

pub(self) async fn allocate_mail_id_like_cpp(
    port: Option<&Arc<dyn PlayerMailPersistencePortLikeCpp>>,
) -> Result<u64, String> {
    if let Some(port) = port {
        port.next_mail_id_like_cpp().await
    } else {
        Ok(FALLBACK_MAIL_ID_SEQ_LIKE_CPP.fetch_add(1, Ordering::Relaxed))
    }
}

/// C++ `MailSender` (`Mail.h:80-112`) — reusable across player mail (#37),
/// quest reward mail (#41), and Auction House settlement (#39).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MailSenderLikeCpp {
    pub message_type: u8,
    pub sender_id: u64,
    pub stationery: i32,
}

impl MailSenderLikeCpp {
    #[must_use]
    pub const fn from_player(sender_guid_low: u64, stationery: i32) -> Self {
        Self {
            message_type: mail_message_type::MAIL_NORMAL,
            sender_id: sender_guid_low,
            stationery,
        }
    }

    #[must_use]
    pub const fn from_auction_house(house_id: u32) -> Self {
        Self {
            message_type: mail_message_type::MAIL_AUCTION,
            sender_id: house_id as u64,
            stationery: mail_stationery::MAIL_STATIONERY_AUCTION,
        }
    }

    #[must_use]
    pub const fn from_creature(entry: u32) -> Self {
        Self {
            message_type: mail_message_type::MAIL_CREATURE,
            sender_id: entry as u64,
            stationery: mail_stationery::MAIL_STATIONERY_DEFAULT,
        }
    }

    #[must_use]
    pub const fn from_gameobject(entry: u32) -> Self {
        Self {
            message_type: mail_message_type::MAIL_GAMEOBJECT,
            sender_id: entry as u64,
            stationery: mail_stationery::MAIL_STATIONERY_DEFAULT,
        }
    }
}

/// C++ `MailDraft` (`Mail.h:133-207`) — builds, commits, and delivers a mail
/// (online and/or offline) with optional money, COD, template, and items.
#[derive(Debug, Clone)]
pub struct MailDraftLikeCpp {
    pub mail_template_id: u16,
    pub need_template_items: bool,
    pub subject: String,
    pub body: String,
    pub money: u64,
    pub cod: u64,
    pub items: Vec<Item>,
    created_item_guids: HashSet<ObjectGuid>,
}

impl MailDraftLikeCpp {
    #[must_use]
    pub fn new(subject: impl Into<String>, body: impl Into<String>) -> Self {
        Self {
            mail_template_id: 0,
            need_template_items: false,
            subject: subject.into(),
            body: body.into(),
            money: 0,
            cod: 0,
            items: Vec::new(),
            created_item_guids: HashSet::new(),
        }
    }

    #[must_use]
    pub fn from_template(mail_template_id: u16) -> Self {
        Self {
            mail_template_id,
            need_template_items: true,
            subject: String::new(),
            body: String::new(),
            money: 0,
            cod: 0,
            items: Vec::new(),
            created_item_guids: HashSet::new(),
        }
    }

    #[must_use]
    pub fn with_money(mut self, money: u64) -> Self {
        self.money = money;
        self
    }

    #[must_use]
    pub fn with_cod(mut self, cod: u64) -> Self {
        self.cod = cod;
        self
    }

    #[must_use]
    pub fn add_item(mut self, item: Item) -> Self {
        self.items.push(item);
        self
    }

    /// C++ `MailDraft::prepareItems` (`Mail.cpp:105-132`): generates up to
    /// `MAX_CLIENT_MAIL_ITEMS_LIKE_CPP` (`12`) items from `LootTemplates_Mail`
    /// (`LootStoreKind::Mail`) and applies the C++ template `123` 100g grant.
    pub fn prepare_items_like_cpp(
        &mut self,
        catalogs: &wow_world_core::session::SessionCatalogs,
        realm_id: u16,
        receiver_guid: ObjectGuid,
        item_guid_generator: &wow_core::ObjectGuidGenerator,
    ) {
        if self.mail_template_id == 0 || !self.need_template_items {
            return;
        }
        self.need_template_items = false;

        // C++ Mail.cpp:112-114: The Good News and The Bad News contains 100g.
        if self.mail_template_id == 123 {
            self.money = 1_000_000;
        }

        let rolled = catalogs.roll_mail_template_loot_items_like_cpp(self.mail_template_id);
        let now = GameTime::now().as_secs() as i64;
        for (item_id, count, random_properties_id, random_properties_seed) in rolled {
            if self.items.len() >= MAX_CLIENT_MAIL_ITEMS_LIKE_CPP {
                break;
            }
            let Some(template) = catalogs.item_storage_template(item_id) else {
                continue;
            };
            let item_guid = ObjectGuid::create_item(realm_id, item_guid_generator.generate());
            let mut item = Item::new(now);
            let max_durability = catalogs.item_template_max_durability(item_id);
            item.initialize_created_state(ItemCreateInfo {
                guid: item_guid,
                item_id,
                context: ItemContext::None,
                owner: Some(receiver_guid),
                max_durability,
                expiration: 0,
                spell_charges: [0; 5],
            });
            item.set_count(count.max(1));
            item.set_bonding(template.bonding);
            if random_properties_id != 0 || random_properties_seed != 0 {
                item.set_random_properties_id(random_properties_id);
                item.set_property_seed(random_properties_seed);
            }
            self.created_item_guids.insert(item_guid);
            self.items.push(item);
        }
    }

    /// Commits the mail (when `port` is installed) and delivers it onto the
    /// online recipient's canonical `Player` + `SMSG_NOTIFY_RECEIVED_MAIL`.
    ///
    /// Reusable by player mail (#37), quest reward mail (#41), and Auction
    /// House settlement (#39).
    #[allow(clippy::too_many_arguments)]
    pub async fn send_mail_to_like_cpp<F>(
        mut self,
        receiver_guid: ObjectGuid,
        sender: MailSenderLikeCpp,
        check_mask: u32,
        deliver_delay_secs: u64,
        port: Option<&Arc<dyn PlayerMailPersistencePortLikeCpp>>,
        deliver_online: F,
    ) -> Result<u64, String>
    where
        F: FnOnce(ObjectGuid, PlayerMailRecord, Vec<Item>, f32) -> bool,
    {
        let mail_id = allocate_mail_id_like_cpp(port).await?;
        let now = GameTime::now().as_secs() as i64;
        let deliver_time = now.saturating_add(deliver_delay_secs as i64);
        let expire_delay = if self.cod > 0 {
            MAIL_EXPIRE_COD_SECS_LIKE_CPP
        } else {
            MAIL_EXPIRE_DEFAULT_SECS_LIKE_CPP
        };
        let expire_time = deliver_time.saturating_add(expire_delay as i64);
        let mut checked = check_mask;
        if !self.body.is_empty() {
            checked |= mail_check_mask::MAIL_CHECK_MASK_HAS_BODY;
        }

        let receiver_low = receiver_guid.counter() as u64;
        let has_items = !self.items.is_empty();
        let mail_row = MailInsertRowLikeCpp {
            mail_id,
            message_type: sender.message_type,
            stationery: sender.stationery as i8,
            mail_template_id: self.mail_template_id,
            sender: sender.sender_id,
            receiver: receiver_low,
            subject: self.subject.clone(),
            body: self.body.clone(),
            has_items,
            expire_time,
            deliver_time,
            money: self.money,
            cod: self.cod,
            checked: checked as u8,
        };

        if let Some(port) = port {
            let item_transfers = self
                .items
                .iter()
                .map(|item| {
                    let guid = item.object().guid();
                    let create_instance = self.created_item_guids.contains(&guid).then(|| {
                        let data = item.data();
                        MailCreatedItemInstanceLikeCpp {
                            item_guid: guid.counter() as u64,
                            item_entry: item.object().entry(),
                            owner_guid: receiver_low,
                            count: data.stack_count.max(1),
                            durability: data.durability,
                            flags: data.dynamic_flags,
                            random_properties_id: data.random_properties_id,
                            random_properties_seed: data.property_seed as i32,
                            context: data.context as u8,
                        }
                    });
                    MailSendItemTransferLikeCpp {
                        item_guid: guid.counter() as u64,
                        from_owner_guid: item.data().owner.counter() as u64,
                        to_owner_guid: receiver_low,
                        delete_from_sender_inventory: false,
                        create_instance,
                    }
                })
                .collect();
            let req = MailSendPersistenceRequestLikeCpp {
                mail: mail_row,
                items: item_transfers,
                sender_money_after: None,
            };
            match port.persist_send_mail_like_cpp(req).await {
                MailPersistenceOutcomeLikeCpp::Committed => {}
                MailPersistenceOutcomeLikeCpp::DefinitelyRolledBack { reason }
                | MailPersistenceOutcomeLikeCpp::CommitOutcomeUnknown { reason } => {
                    return Err(reason);
                }
            }
        }

        let mut mail_item_records = Vec::with_capacity(self.items.len());
        for item in &mut self.items {
            item.set_owner_guid(receiver_guid);
            item.set_contained_in(receiver_guid);
            mail_item_records.push(PlayerMailItemRecord {
                item_guid: item.object().guid().counter() as u64,
                item_entry: item.object().entry(),
            });
        }

        let record = PlayerMailRecord {
            mail_id,
            message_type: sender.message_type,
            sender: sender.sender_id,
            receiver: receiver_low,
            template_id: (self.mail_template_id != 0).then_some(u32::from(self.mail_template_id)),
            deliver_time: deliver_time.max(0) as u64,
            expire_time: expire_time.max(0) as u64,
            checked_flags: checked,
            stationery_id: sender.stationery,
            subject: self.subject,
            body: self.body,
            money: self.money,
            cod: self.cod,
            items: mail_item_records,
            state: mail_state::MAIL_STATE_UNCHANGED,
        };

        let _ = deliver_online(receiver_guid, record, self.items, deliver_delay_secs as f32);

        Ok(mail_id)
    }
}

pub(self) fn normalize_player_name_like_cpp(raw: &str) -> String {
    let trimmed = raw.trim();
    let mut chars = trimmed.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let mut normalized = String::with_capacity(trimmed.len());
    for ch in first.to_uppercase() {
        normalized.push(ch);
    }
    for ch in chars {
        for lower in ch.to_lowercase() {
            normalized.push(lower);
        }
    }
    normalized
}

pub(self) const fn race_is_alliance_like_cpp(race: u8) -> bool {
    matches!(race, 1 | 3 | 4 | 7 | 11 | 22 | 25 | 29 | 30 | 32 | 34 | 37)
}

pub(self) fn item_to_mail_attached_item_like_cpp(
    position: u8,
    item: &Item,
    fallback_entry: u32,
) -> MailAttachedItem {
    let data = item.data();
    let enchants = data
        .enchantments
        .iter()
        .enumerate()
        .filter(|(_, e)| e.id != 0)
        .map(|(slot, e)| MailItemEnchantData {
            id: e.id,
            expiration: e.duration,
            charges: i32::from(e.charges),
            slot: slot as u8,
        })
        .collect();
    let gems = data
        .gems
        .iter()
        .enumerate()
        .filter(|(_, g)| g.item_id != 0)
        .map(|(slot, g)| MailItemGemData {
            slot: slot as u8,
            item: ItemInstance {
                item_id: g.item_id as i32,
                random_properties_seed: 0,
                random_properties_id: 0,
                item_bonus: None,
                modifications: wow_packet::packets::item::ItemModList::default(),
            },
        })
        .collect();
    MailAttachedItem {
        position,
        attach_id: item.object().guid().counter() as u64,
        item: ItemInstance {
            item_id: if item.object().entry() != 0 {
                item.object().entry() as i32
            } else {
                fallback_entry as i32
            },
            random_properties_seed: data.property_seed,
            random_properties_id: data.random_properties_id,
            item_bonus: None,
            modifications: wow_packet::packets::item::ItemModList::default(),
        },
        count: item.count() as i32,
        charges: data.spell_charges[0],
        max_durability: data.max_durability,
        durability: data.durability as i32,
        unlocked: !item.is_locked(),
        enchants,
        gems,
    }
}

pub(self) fn item_create_data_from_item_like_cpp(
    item: &Item,
    container_slots: u32,
) -> ItemCreateData {
    let data = item.data();
    let mut enchantments = [ItemEnchantmentValuesUpdate::default(); 13];
    for (dst, src) in enchantments.iter_mut().zip(data.enchantments.iter()) {
        *dst = ItemEnchantmentValuesUpdate {
            item_enchantment_mask: 0x1F,
            id: src.id,
            duration: src.duration,
            charges: src.charges,
            field_a: src.field_a,
            field_b: src.field_b,
        };
    }
    ItemCreateData {
        item_guid: item.object().guid(),
        entry_id: item.object().entry() as i32,
        owner_guid: data.owner,
        contained_in: data.contained_in,
        stack_count: data.stack_count,
        dynamic_flags: data.dynamic_flags,
        durability: data.durability,
        max_durability: data.max_durability,
        random_properties_seed: data.property_seed,
        random_properties_id: data.random_properties_id,
        enchantments,
        gems: wow_world_inventory::loaded_item_support::loaded_socketed_gem_create_updates_like_cpp(
            &data.gems,
        ),
        context: u8::try_from(data.context).unwrap_or(0),
        container_slots,
        container_item_guids: [ObjectGuid::EMPTY; 36],
    }
}

pub(self) fn store_mail_item_with_plan_like_cpp(
    player: &mut Player,
    item: Item,
    inventory_type: Option<u8>,
    plan: &TradeStorePlanLikeCpp,
) -> (Vec<Item>, Vec<(ObjectGuid, u32)>) {
    let mut stored = Vec::new();
    let mut merged = Vec::new();
    for action in &plan.actions {
        match *action {
            TradeStoreActionLikeCpp::Merge {
                target_guid,
                new_count,
                ..
            } => {
                if player.trade_set_stack_count_like_cpp(target_guid, new_count) {
                    merged.push((target_guid, new_count));
                }
            }
            TradeStoreActionLikeCpp::Store { bag, slot, count } => {
                let mut placed = item.clone();
                placed.set_count(count);
                let db_guid = placed.object().guid().counter() as u64;
                if player.trade_store_item_like_cpp(placed, db_guid, inventory_type, bag, slot)
                    && let Some(stored_item) = player.trade_item_at_like_cpp(bag, slot)
                {
                    stored.push(stored_item.clone());
                }
            }
        }
    }
    (stored, merged)
}

pub(self) fn plan_mail_take_item_persistence_like_cpp(
    player: &Player,
    plan: &TradeStorePlanLikeCpp,
) -> (Option<(u64, u8, u32)>, Vec<(u64, u32)>) {
    let mut store_destination = None;
    let mut merge_updates = Vec::new();
    for action in &plan.actions {
        match *action {
            TradeStoreActionLikeCpp::Merge {
                target_guid,
                new_count,
                ..
            } => {
                merge_updates.push((target_guid.counter() as u64, new_count));
            }
            TradeStoreActionLikeCpp::Store { bag, slot, count } => {
                let bag_guid = if bag == INVENTORY_SLOT_BAG_0 {
                    0
                } else {
                    player
                        .inventory_runtime_like_cpp()
                        .inventory_items()
                        .get(&bag)
                        .map(|rec| rec.guid.counter() as u64)
                        .or_else(|| {
                            player
                                .inventory()
                                .bags
                                .get(usize::from(bag))
                                .and_then(Option::as_ref)
                                .map(|bag_state| bag_state.bag_guid.counter() as u64)
                        })
                        .unwrap_or(0)
                };
                store_destination = Some((bag_guid, slot, count));
            }
        }
    }
    (store_destination, merge_updates)
}

pub(self) fn apply_pending_durable_loot_money_completion_like_cpp(
    player: &mut Player,
    completion: &wow_world_core::loot_persistence::DurableLootMoneyCompletionLikeCpp,
) -> bool {
    if completion
        .applied
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return false;
    }
    let old_money = player.money();
    let new_money = old_money
        .checked_add(completion.durable_applied_amount)
        .filter(|money| *money <= MAX_MONEY_AMOUNT)
        .unwrap_or(old_money);
    player.set_money(new_money);
    true
}
