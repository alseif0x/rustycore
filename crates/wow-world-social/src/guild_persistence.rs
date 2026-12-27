// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Guild persistence hydration and durable write coordination (Part-2 P2.1c / #48).

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::Arc;

use tracing::warn;
use wow_core::ObjectGuid;
use wow_persistence::{
    GuildCreatePersistRequestLikeCpp, GuildEventLogPersistRowLikeCpp,
    GuildPersistenceOutcomeLikeCpp, GuildPersistencePortLikeCpp, GuildRankPersistRowLikeCpp,
    LoadedGuildSnapshotLikeCpp, LoadedPetitionSnapshotLikeCpp,
};
use wow_social::guild::{
    GUILD_BANK_MAX_SLOTS_LIKE_CPP, GUILD_BANK_MAX_TABS, GUILD_BANK_MONEY_LOGS_TAB_LIKE_CPP, Guild,
    GuildBankEventLogTypeLikeCpp, GuildBankLogEntryLikeCpp, GuildBankSlotItemLikeCpp,
    GuildBankTabLikeCpp, GuildBankTabRight, GuildEmblemInfo, GuildEventLogEntry, GuildEventLogType,
    GuildMember, GuildMemberSeed, GuildPetition, GuildRankInfo, GuildRegistry, member_flags,
};

use crate::guild_handlers::GuildHandlerCxLikeCpp;

fn decode_bank_event_log_type(raw: u8) -> Option<GuildBankEventLogTypeLikeCpp> {
    match raw {
        1 => Some(GuildBankEventLogTypeLikeCpp::DepositItem),
        2 => Some(GuildBankEventLogTypeLikeCpp::WithdrawItem),
        3 => Some(GuildBankEventLogTypeLikeCpp::MoveItem),
        4 => Some(GuildBankEventLogTypeLikeCpp::DepositMoney),
        5 => Some(GuildBankEventLogTypeLikeCpp::WithdrawMoney),
        6 => Some(GuildBankEventLogTypeLikeCpp::RepairMoney),
        7 => Some(GuildBankEventLogTypeLikeCpp::MoveItem2),
        9 => Some(GuildBankEventLogTypeLikeCpp::BuySlot),
        10 => Some(GuildBankEventLogTypeLikeCpp::CashFlowDeposit),
        _ => None,
    }
}

fn decode_event_log_type(raw: u8) -> Option<GuildEventLogType> {
    match raw {
        1 => Some(GuildEventLogType::InvitePlayer),
        2 => Some(GuildEventLogType::JoinGuild),
        3 => Some(GuildEventLogType::PromotePlayer),
        4 => Some(GuildEventLogType::DemotePlayer),
        5 => Some(GuildEventLogType::UninvitePlayer),
        6 => Some(GuildEventLogType::LeaveGuild),
        _ => None,
    }
}

/// Hydrates `GuildRegistry` from a startup MariaDB snapshot (`GuildMgr::LoadGuilds`).
#[must_use]
pub fn hydrate_guild_registry_from_snapshot_like_cpp(
    registry: &GuildRegistry,
    snapshot: LoadedGuildSnapshotLikeCpp,
    realm_id: u16,
) -> usize {
    let mut bank_rights_by_key: HashMap<(u64, u8), [GuildBankTabRight; GUILD_BANK_MAX_TABS]> =
        HashMap::new();
    for br in snapshot.bank_rights {
        let tab_idx = usize::from(br.tab_id);
        if tab_idx < GUILD_BANK_MAX_TABS {
            let entry = bank_rights_by_key
                .entry((br.guild_id, br.rank_id))
                .or_insert_with(|| [GuildBankTabRight::default(); GUILD_BANK_MAX_TABS]);
            entry[tab_idx] = GuildBankTabRight {
                flags: br.rights,
                withdraw_item_limit: br.slots_per_day,
            };
        }
    }

    let mut ranks_by_guild: HashMap<u64, Vec<GuildRankInfo>> = HashMap::new();
    for r in snapshot.ranks {
        let tab_rights = bank_rights_by_key
            .remove(&(r.guild_id, r.rank_id))
            .unwrap_or([GuildBankTabRight::default(); GUILD_BANK_MAX_TABS]);
        ranks_by_guild
            .entry(r.guild_id)
            .or_default()
            .push(GuildRankInfo {
                rank_id: r.rank_id,
                rank_order: r.rank_order,
                name: r.name,
                rights: r.rights,
                bank_money_per_day: r.bank_money_per_day,
                tab_rights,
            });
    }

    let mut withdraws_by_player: HashMap<u64, ([u32; GUILD_BANK_MAX_TABS], u64)> = HashMap::new();
    for w in snapshot.member_withdraws {
        withdraws_by_player.insert(w.player_guid_low, (w.tab_slots, w.money));
    }

    let mut members_by_guild: HashMap<u64, BTreeMap<ObjectGuid, GuildMember>> = HashMap::new();
    for m in snapshot.members {
        let guid = ObjectGuid::create_player(realm_id, m.player_guid_low as i64);
        let (withdraw_tabs, withdraw_money) = withdraws_by_player
            .get(&m.player_guid_low)
            .copied()
            .unwrap_or(([0; GUILD_BANK_MAX_TABS], 0));
        members_by_guild.entry(m.guild_id).or_default().insert(
            guid,
            GuildMember {
                guid,
                account_id: m.account_id,
                name: m.name,
                rank_id: m.rank_id,
                level: m.level,
                class_id: m.class_id,
                race_id: m.race_id,
                gender: m.gender,
                area_id: m.zone_id,
                flags: member_flags::NONE,
                public_note: m.public_note,
                officer_note: m.officer_note,
                logout_time: m.logout_time,
                achievement_points: 0,
                bank_withdraw_money: withdraw_money,
                bank_withdraw_tab_slots: withdraw_tabs,
            },
        );
    }

    let mut bank_tabs_by_guild: HashMap<u64, BTreeMap<u8, GuildBankTabLikeCpp>> = HashMap::new();
    for t in snapshot.bank_tabs {
        if usize::from(t.tab_id) >= GUILD_BANK_MAX_TABS {
            continue;
        }
        bank_tabs_by_guild.entry(t.guild_id).or_default().insert(
            t.tab_id,
            GuildBankTabLikeCpp {
                tab_id: t.tab_id,
                name: t.name,
                icon: t.icon,
                text: t.text,
                slots: BTreeMap::new(),
                slot_metadata: BTreeMap::new(),
                item_log: VecDeque::new(),
            },
        );
    }
    for item in snapshot.bank_items {
        if usize::from(item.tab_id) >= GUILD_BANK_MAX_TABS
            || item.slot_id >= GUILD_BANK_MAX_SLOTS_LIKE_CPP
        {
            continue;
        }
        if let Some(tab) = bank_tabs_by_guild
            .get_mut(&item.guild_id)
            .and_then(|tabs| tabs.get_mut(&item.tab_id))
        {
            tab.slots.insert(
                item.slot_id,
                GuildBankSlotItemLikeCpp {
                    item_guid: ObjectGuid::create_item(realm_id, item.item_guid_low as i64),
                    item_entry: item.item_entry,
                    count: item.count.max(1),
                    max_stack: item.count.max(1),
                },
            );
        }
    }
    let mut bank_money_logs_by_guild: HashMap<u64, VecDeque<GuildBankLogEntryLikeCpp>> =
        HashMap::new();
    for ev in snapshot.bank_event_logs {
        let Some(event_type) = decode_bank_event_log_type(ev.event_type) else {
            continue;
        };
        let entry = GuildBankLogEntryLikeCpp {
            log_guid: ev.log_guid,
            tab_id: ev.tab_id,
            event_type,
            player_guid: ObjectGuid::create_player(realm_id, ev.player_guid_low as i64),
            item_or_money: ev.item_or_money,
            item_stack_count: ev.item_stack_count,
            dest_tab_id: ev.dest_tab_id,
            timestamp: ev.timestamp,
        };
        if ev.tab_id == GUILD_BANK_MONEY_LOGS_TAB_LIKE_CPP {
            bank_money_logs_by_guild
                .entry(ev.guild_id)
                .or_default()
                .push_back(entry);
        } else if let Some(tab) = bank_tabs_by_guild
            .get_mut(&ev.guild_id)
            .and_then(|tabs| tabs.get_mut(&ev.tab_id))
        {
            tab.item_log.push_back(entry);
        }
    }

    let mut logs_by_guild: HashMap<u64, VecDeque<GuildEventLogEntry>> = HashMap::new();
    for ev in snapshot.event_logs {
        let Some(event_type) = decode_event_log_type(ev.event_type) else {
            continue;
        };
        let p1 = if ev.player_guid_1_low == 0 {
            ObjectGuid::EMPTY
        } else {
            ObjectGuid::create_player(realm_id, ev.player_guid_1_low as i64)
        };
        let p2 = if ev.player_guid_2_low == 0 {
            ObjectGuid::EMPTY
        } else {
            ObjectGuid::create_player(realm_id, ev.player_guid_2_low as i64)
        };
        logs_by_guild
            .entry(ev.guild_id)
            .or_default()
            .push_back(GuildEventLogEntry {
                log_guid: ev.log_guid,
                event_type,
                player_guid1: p1,
                player_guid2: p2,
                new_rank: ev.new_rank,
                timestamp: ev.timestamp,
            });
    }

    let mut loaded = 0usize;
    for g in snapshot.guilds {
        let leader_guid = ObjectGuid::create_player(realm_id, g.leader_guid_low as i64);
        let mut guild = Guild::from_loaded(
            g.guild_id,
            g.name,
            leader_guid,
            GuildEmblemInfo {
                style: g.emblem_style.max(0) as u32,
                color: g.emblem_color.max(0) as u32,
                border_style: g.border_style.max(0) as u32,
                border_color: g.border_color.max(0) as u32,
                background_color: g.background_color.max(0) as u32,
            },
            g.info_text,
            g.motd,
            g.created_date,
            g.bank_money,
            0,
            ranks_by_guild.remove(&g.guild_id).unwrap_or_default(),
            members_by_guild.remove(&g.guild_id).unwrap_or_default(),
            logs_by_guild.remove(&g.guild_id).unwrap_or_default(),
        );
        let tabs: Vec<GuildBankTabLikeCpp> = bank_tabs_by_guild
            .remove(&g.guild_id)
            .map(|m| m.into_values().collect())
            .unwrap_or_default();
        let money_log = bank_money_logs_by_guild
            .remove(&g.guild_id)
            .unwrap_or_default();
        if !tabs.is_empty() || !money_log.is_empty() {
            guild.hydrate_bank_state_like_cpp(tabs, money_log);
        }
        registry.insert_loaded_guild(guild);
        loaded += 1;
    }
    loaded
}

/// Hydrates active guild charter petitions and signatures into `GuildRegistry`
/// from a startup MariaDB snapshot (`PetitionMgr::LoadPetitions` + `LoadSignatures`).
#[must_use]
pub fn hydrate_guild_petitions_from_snapshot_like_cpp(
    registry: &GuildRegistry,
    snapshot: LoadedPetitionSnapshotLikeCpp,
    realm_id: u16,
) -> (usize, usize) {
    let mut sigs_by_petition: HashMap<u64, Vec<(u32, ObjectGuid, GuildMemberSeed)>> =
        HashMap::new();
    let mut sig_count = 0usize;
    for sig in snapshot.signatures {
        let signer_guid = ObjectGuid::create_player(realm_id, sig.player_guid_low as i64);
        let seed = GuildMemberSeed {
            guid: signer_guid,
            account_id: sig.player_account_id,
            name: sig.name,
            level: sig.level.max(1),
            class_id: sig.class_id,
            race_id: sig.race_id,
            gender: sig.gender,
            area_id: sig.zone_id,
            online: false,
            now_unix: sig.logout_time,
        };
        sigs_by_petition
            .entry(sig.petition_guid_low)
            .or_default()
            .push((sig.player_account_id, signer_guid, seed));
    }

    let mut petitions_loaded = 0usize;
    for row in snapshot.petitions {
        let item_guid = ObjectGuid::create_item(realm_id, row.petition_guid_low as i64);
        let owner_guid = ObjectGuid::create_player(realm_id, row.owner_guid_low as i64);
        let signatures = sigs_by_petition
            .remove(&row.petition_guid_low)
            .unwrap_or_default();
        sig_count = sig_count.saturating_add(signatures.len());
        registry.hydrate_petition_like_cpp(GuildPetition {
            item_guid,
            owner_guid,
            owner_account_id: row.owner_account_id,
            owner_race: row.owner_race,
            title: row.name,
            signatures,
        });
        petitions_loaded = petitions_loaded.saturating_add(1);
    }
    (petitions_loaded, sig_count)
}

/// Convert a [`GuildRankInfo`] into its persistence payload.
#[must_use]
pub fn guild_rank_persist_row_like_cpp(rank: &GuildRankInfo) -> GuildRankPersistRowLikeCpp {
    let mut tab_rights = [(0i8, 0u32); 8];
    for (i, tr) in rank.tab_rights.iter().enumerate() {
        tab_rights[i] = (tr.flags, tr.withdraw_item_limit);
    }
    GuildRankPersistRowLikeCpp {
        rank_id: rank.rank_id,
        rank_order: rank.rank_order,
        name: rank.name.clone(),
        rights: rank.rights,
        bank_money_per_day: rank.bank_money_per_day,
        tab_rights,
    }
}

/// Build an atomic [`GuildCreatePersistRequestLikeCpp`] from a newly created [`Guild`].
#[must_use]
pub fn guild_create_persist_request_like_cpp(guild: &Guild) -> GuildCreatePersistRequestLikeCpp {
    GuildCreatePersistRequestLikeCpp {
        guild_id: guild.id,
        name: guild.name.clone(),
        leader_guid_low: guild.leader_guid.counter() as u64,
        created_date: guild.created_date,
        ranks: guild
            .ranks
            .iter()
            .map(guild_rank_persist_row_like_cpp)
            .collect(),
    }
}

pub(crate) fn latest_event_log_row_like_cpp(
    guild: &Guild,
) -> Option<GuildEventLogPersistRowLikeCpp> {
    guild
        .event_log
        .back()
        .map(|ev| GuildEventLogPersistRowLikeCpp {
            log_guid: ev.log_guid,
            event_type: ev.event_type as u8,
            player_guid_1_low: ev.player_guid1.counter() as u64,
            player_guid_2_low: ev.player_guid2.counter() as u64,
            new_rank: ev.new_rank,
            timestamp: ev.timestamp,
        })
}

fn log_outcome(op: &str, guild_id: u64, outcome: GuildPersistenceOutcomeLikeCpp) {
    match outcome {
        GuildPersistenceOutcomeLikeCpp::Committed => {}
        GuildPersistenceOutcomeLikeCpp::DefinitelyRolledBack { reason } => {
            warn!(guild_id, op, "Guild persistence rolled back: {reason}");
        }
        GuildPersistenceOutcomeLikeCpp::CommitOutcomeUnknown { reason } => {
            warn!(
                guild_id,
                op, "Guild persistence COMMIT outcome unknown: {reason}"
            );
        }
    }
}

impl GuildHandlerCxLikeCpp<'_> {
    pub(crate) fn guild_persistence_port(&self) -> Option<Arc<dyn GuildPersistencePortLikeCpp>> {
        self.hub.shared().core.directory.guild_persistence.clone()
    }

    pub(crate) async fn persist_add_member(
        &self,
        guild_id: u64,
        member_guid: ObjectGuid,
        rank_id: u8,
        event_log: Option<GuildEventLogPersistRowLikeCpp>,
    ) {
        if let Some(port) = self.guild_persistence_port() {
            let outcome = port
                .add_member_like_cpp(guild_id, member_guid.counter() as u64, rank_id, event_log)
                .await;
            log_outcome("add_member", guild_id, outcome);
        }
    }

    pub(crate) async fn persist_remove_member(
        &self,
        guild_id: u64,
        member_guid: ObjectGuid,
        event_log: Option<GuildEventLogPersistRowLikeCpp>,
    ) {
        if let Some(port) = self.guild_persistence_port() {
            let outcome = port
                .remove_member_like_cpp(guild_id, member_guid.counter() as u64, event_log)
                .await;
            log_outcome("remove_member", guild_id, outcome);
        }
    }

    pub(crate) async fn persist_disband_guild(&self, guild_id: u64) {
        if let Some(port) = self.guild_persistence_port() {
            let outcome = port.disband_guild_like_cpp(guild_id).await;
            log_outcome("disband_guild", guild_id, outcome);
        }
    }

    pub(crate) async fn persist_member_rank(
        &self,
        guild_id: u64,
        member_guid: ObjectGuid,
        new_rank: u8,
        event_log: Option<GuildEventLogPersistRowLikeCpp>,
    ) {
        if let Some(port) = self.guild_persistence_port() {
            let outcome = port
                .update_member_rank_like_cpp(
                    guild_id,
                    member_guid.counter() as u64,
                    new_rank,
                    event_log,
                )
                .await;
            log_outcome("update_member_rank", guild_id, outcome);
        }
    }

    pub(crate) async fn persist_leader_change(
        &self,
        guild_id: u64,
        old_leader: ObjectGuid,
        old_new_rank: u8,
        new_leader: ObjectGuid,
        new_leader_rank: u8,
    ) {
        if let Some(port) = self.guild_persistence_port() {
            let outcome = port
                .update_leader_like_cpp(
                    guild_id,
                    old_leader.counter() as u64,
                    old_new_rank,
                    new_leader.counter() as u64,
                    new_leader_rank,
                )
                .await;
            log_outcome("update_leader", guild_id, outcome);
        }
    }

    pub(crate) async fn persist_motd(&self, guild_id: u64, motd: String) {
        if let Some(port) = self.guild_persistence_port() {
            let outcome = port.update_motd_like_cpp(guild_id, motd).await;
            log_outcome("update_motd", guild_id, outcome);
        }
    }

    pub(crate) async fn persist_info_text(&self, guild_id: u64, info_text: String) {
        if let Some(port) = self.guild_persistence_port() {
            let outcome = port.update_info_text_like_cpp(guild_id, info_text).await;
            log_outcome("update_info_text", guild_id, outcome);
        }
    }

    pub(crate) async fn persist_member_note(
        &self,
        guild_id: u64,
        member_guid: ObjectGuid,
        note: String,
        is_public: bool,
    ) {
        if let Some(port) = self.guild_persistence_port() {
            let outcome = port
                .update_member_note_like_cpp(member_guid.counter() as u64, note, is_public)
                .await;
            log_outcome("update_member_note", guild_id, outcome);
        }
    }

    pub(crate) async fn persist_add_rank(&self, guild_id: u64, rank: GuildRankPersistRowLikeCpp) {
        if let Some(port) = self.guild_persistence_port() {
            let outcome = port.add_rank_like_cpp(guild_id, rank).await;
            log_outcome("add_rank", guild_id, outcome);
        }
    }

    pub(crate) async fn persist_delete_rank(
        &self,
        guild_id: u64,
        rank_id: u8,
        reordered: Vec<(u8, u8)>,
    ) {
        if let Some(port) = self.guild_persistence_port() {
            let outcome = port
                .delete_rank_like_cpp(guild_id, rank_id, reordered)
                .await;
            log_outcome("delete_rank", guild_id, outcome);
        }
    }

    pub(crate) async fn persist_shift_ranks(&self, guild_id: u64, reordered: Vec<(u8, u8)>) {
        if let Some(port) = self.guild_persistence_port() {
            let outcome = port.shift_rank_orders_like_cpp(guild_id, reordered).await;
            log_outcome("shift_ranks", guild_id, outcome);
        }
    }

    pub(crate) async fn persist_rank_permissions(
        &self,
        guild_id: u64,
        rank: GuildRankPersistRowLikeCpp,
    ) {
        if let Some(port) = self.guild_persistence_port() {
            let outcome = port.update_rank_permissions_like_cpp(guild_id, rank).await;
            log_outcome("update_rank_permissions", guild_id, outcome);
        }
    }
}

impl<'a> crate::guild_bank_handlers::GuildBankHandlerCxLikeCpp<'a> {
    fn guild_persistence_port(&self) -> Option<Arc<dyn GuildPersistencePortLikeCpp>> {
        self.hub.shared().core.directory.guild_persistence.clone()
    }

    pub(crate) async fn persist_bank_tab_info_committed_like_cpp(
        &self,
        guild_id: u64,
        tab_id: u8,
        name: String,
        icon: String,
    ) -> bool {
        let Some(port) = self.guild_persistence_port() else {
            return true;
        };
        let outcome = port
            .update_guild_bank_tab_info_like_cpp(guild_id, tab_id, name, icon)
            .await;
        let ok = matches!(outcome, GuildPersistenceOutcomeLikeCpp::Committed);
        log_outcome("update_guild_bank_tab_info", guild_id, outcome);
        ok
    }

    pub(crate) async fn persist_bank_tab_text_committed_like_cpp(
        &self,
        guild_id: u64,
        tab_id: u8,
        text: String,
    ) -> bool {
        let Some(port) = self.guild_persistence_port() else {
            return true;
        };
        let outcome = port
            .update_guild_bank_tab_text_like_cpp(guild_id, tab_id, text)
            .await;
        let ok = matches!(outcome, GuildPersistenceOutcomeLikeCpp::Committed);
        log_outcome("update_guild_bank_tab_text", guild_id, outcome);
        ok
    }

    pub(crate) async fn persist_bank_money_committed_like_cpp(
        &self,
        guild_id: u64,
        new_bank_money: u64,
        member_withdraw_money: Option<(u64, u64)>,
        event_log: Option<wow_persistence::GuildBankEventLogPersistRowLikeCpp>,
    ) -> bool {
        let Some(port) = self.guild_persistence_port() else {
            return true;
        };
        let outcome = port
            .update_guild_bank_money_like_cpp(
                guild_id,
                new_bank_money,
                member_withdraw_money,
                event_log,
            )
            .await;
        let ok = matches!(outcome, GuildPersistenceOutcomeLikeCpp::Committed);
        log_outcome("update_guild_bank_money", guild_id, outcome);
        ok
    }

    pub(crate) async fn persist_bank_item_committed_like_cpp(
        &self,
        guild_id: u64,
        tab_id: u8,
        slot_id: u8,
        item_guid_low: Option<u64>,
        member_withdraw_tabs: Option<(u64, [u32; 8])>,
        event_log: Option<wow_persistence::GuildBankEventLogPersistRowLikeCpp>,
    ) -> bool {
        let Some(port) = self.guild_persistence_port() else {
            return true;
        };
        let outcome = port
            .upsert_guild_bank_item_like_cpp(
                guild_id,
                tab_id,
                slot_id,
                item_guid_low,
                member_withdraw_tabs,
                event_log,
            )
            .await;
        let ok = matches!(outcome, GuildPersistenceOutcomeLikeCpp::Committed);
        log_outcome("upsert_guild_bank_item", guild_id, outcome);
        ok
    }
}

#[cfg(test)]
mod bank_hydration_tests {
    use super::*;
    use wow_persistence::{
        LoadedGuildBankEventLogRowLikeCpp, LoadedGuildBankItemRowLikeCpp,
        LoadedGuildBankTabRowLikeCpp, LoadedGuildMemberRowLikeCpp,
        LoadedGuildMemberWithdrawRowLikeCpp, LoadedGuildRowLikeCpp,
    };

    #[test]
    fn hydrate_guild_bank_tabs_items_logs_and_daily_withdrawals_like_cpp() {
        let reg = GuildRegistry::new();
        let snap = LoadedGuildSnapshotLikeCpp {
            guilds: vec![LoadedGuildRowLikeCpp {
                guild_id: 42,
                name: "Argent Crusade".into(),
                leader_guid_low: 1001,
                emblem_style: 0,
                emblem_color: 0,
                border_style: 0,
                border_color: 0,
                background_color: 0,
                info_text: String::new(),
                motd: String::new(),
                created_date: 1_700_000_000,
                bank_money: 500_000,
            }],
            members: vec![LoadedGuildMemberRowLikeCpp {
                guild_id: 42,
                player_guid_low: 1001,
                rank_id: 0,
                public_note: String::new(),
                officer_note: String::new(),
                name: "Tirion".into(),
                level: 80,
                race_id: 1,
                class_id: 2,
                gender: 0,
                zone_id: 4395,
                account_id: 1,
                logout_time: 1_700_000_000,
            }],
            bank_tabs: vec![LoadedGuildBankTabRowLikeCpp {
                guild_id: 42,
                tab_id: 0,
                name: "Flasks".into(),
                icon: "INV_Potion_01".into(),
                text: "Raid consumes".into(),
            }],
            bank_items: vec![LoadedGuildBankItemRowLikeCpp {
                guild_id: 42,
                tab_id: 0,
                slot_id: 3,
                item_guid_low: 88_001,
                item_entry: 46_377,
                count: 20,
            }],
            bank_event_logs: vec![
                LoadedGuildBankEventLogRowLikeCpp {
                    guild_id: 42,
                    log_guid: 1,
                    tab_id: 0,
                    event_type: 1,
                    player_guid_low: 1001,
                    item_or_money: 46_377,
                    item_stack_count: 20,
                    dest_tab_id: 0,
                    timestamp: 1_700_000_100,
                },
                LoadedGuildBankEventLogRowLikeCpp {
                    guild_id: 42,
                    log_guid: 2,
                    tab_id: GUILD_BANK_MONEY_LOGS_TAB_LIKE_CPP,
                    event_type: 4,
                    player_guid_low: 1001,
                    item_or_money: 500_000,
                    item_stack_count: 0,
                    dest_tab_id: 0,
                    timestamp: 1_700_000_200,
                },
            ],
            member_withdraws: vec![LoadedGuildMemberWithdrawRowLikeCpp {
                player_guid_low: 1001,
                tab_slots: [2, 0, 0, 0, 0, 0, 0, 0],
                money: 25_000,
            }],
            ..Default::default()
        };

        assert_eq!(
            hydrate_guild_registry_from_snapshot_like_cpp(&reg, snap, 1),
            1
        );
        let guild = reg.get_by_id(42).expect("hydrated guild 42");
        assert_eq!(guild.bank_tabs_count, 1);
        assert_eq!(guild.bank_tabs[0].name, "Flasks");
        assert_eq!(guild.bank_tabs[0].text, "Raid consumes");
        let vaulted = guild.bank_tabs[0].slots.get(&3).expect("slot 3");
        assert_eq!(vaulted.item_entry, 46_377);
        assert_eq!(vaulted.count, 20);
        assert_eq!(guild.bank_tabs[0].item_log.len(), 1);
        assert_eq!(guild.bank_money_log.len(), 1);
        let leader = ObjectGuid::create_player(1, 1001);
        assert_eq!(guild.members[&leader].bank_withdraw_money, 25_000);
        assert_eq!(guild.members[&leader].bank_withdraw_tab_slots[0], 2);
    }
}
