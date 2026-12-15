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
    LoadedGuildSnapshotLikeCpp,
};
use wow_social::guild::{
    GUILD_BANK_MAX_TABS, Guild, GuildBankTabRight, GuildEmblemInfo, GuildEventLogEntry,
    GuildEventLogType, GuildMember, GuildRankInfo, GuildRegistry, member_flags,
};

use crate::guild_handlers::GuildHandlerCxLikeCpp;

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

    let mut members_by_guild: HashMap<u64, BTreeMap<ObjectGuid, GuildMember>> = HashMap::new();
    for m in snapshot.members {
        let guid = ObjectGuid::create_player(realm_id, m.player_guid_low as i64);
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
                bank_withdraw_money: 0,
                bank_withdraw_tab_slots: [0; GUILD_BANK_MAX_TABS],
            },
        );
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
        let guild = Guild::from_loaded(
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
        registry.insert_loaded_guild(guild);
        loaded += 1;
    }
    loaded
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
            warn!(guild_id, op, "Guild persistence COMMIT outcome unknown: {reason}");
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

    pub(crate) async fn persist_emblem(&self, guild_id: u64, emblem: GuildEmblemInfo) {
        if let Some(port) = self.guild_persistence_port() {
            let outcome = port
                .update_emblem_like_cpp(
                    guild_id,
                    emblem.style as i32,
                    emblem.color as i32,
                    emblem.border_style as i32,
                    emblem.border_color as i32,
                    emblem.background_color as i32,
                )
                .await;
            log_outcome("update_emblem", guild_id, outcome);
        }
    }
}
