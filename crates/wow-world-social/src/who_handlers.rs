// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! `/who` (`CMSG_WHO`) and `/whois` (`CMSG_WHO_IS`) handlers (Part-2 Wave P2.3 / #48).
//!
//! C++ anchors (`/home/server/woltk-trinity-legacy`):
//! - `Handlers/MiscHandler.cpp:85-238` (`WorldSession::HandleWhoOpcode`)
//! - `Handlers/MiscHandler.cpp:805-850` (`WorldSession::HandleWhoIsOpcode`)

use tracing::warn;
use wow_core::ObjectGuid;
use wow_core::guid::HighGuid;
use wow_data::{
    RBAC_PERM_OPCODE_WHOIS, RBAC_PERM_TWO_SIDE_WHO_LIST, RBAC_PERM_WHO_SEE_ALL_SEC_LEVELS,
};
use wow_packet::packets::query::PlayerGuidLookupData;
use wow_packet::packets::who::{
    WhoEntry, WhoIsRequest, WhoIsResponse, WhoRequestPkt, WhoResponsePkt,
};
use wow_packet::{ClientPacket, WorldPacket};
use wow_world_core::session::directory::{
    OnlineWhoPlayerSnapshotLikeCpp, online_who_players_from_core_like_cpp,
};

use crate::friend_broadcast::{
    DEFAULT_GM_LEVEL_IN_WHO_LIST_LIKE_CPP, is_visible_globally_for_like_cpp,
};
use crate::guild_handlers::GuildHandlerCxLikeCpp;

const MAX_WHO_AREAS_LIKE_CPP: usize = 10;
const MAX_WHO_WORDS_LIKE_CPP: usize = 4;
const MAX_WHO_RESULTS_LIKE_CPP: usize = 50;

/// Alliance = 0, Horde = 1 (matches C++ `Player::TeamForRace`).
fn race_team_id(race: u8) -> u8 {
    match race {
        1 | 3 | 4 | 7 | 11 => 0,
        _ => 1,
    }
}

fn race_mask_matches(race_filter: i64, race: u8) -> bool {
    if race_filter == -1 || race == 0 || race > 63 {
        return true;
    }
    ((race_filter as u64) & (1u64 << (race - 1))) != 0
}

fn class_mask_matches(class_filter: i32, class: u8) -> bool {
    if class_filter < 0 || class > 31 {
        return true;
    }
    ((class_filter as u32) & (1u32 << class)) != 0
}

/// Filter online players according to C++ `WorldSession::HandleWhoOpcode` rules.
pub fn filter_who_players_like_cpp(
    requester_guid: ObjectGuid,
    requester_team: u8,
    requester_is_gm: bool,
    pkt: &WhoRequestPkt,
    online: &[OnlineWhoPlayerSnapshotLikeCpp],
    guild_lookup: impl Fn(ObjectGuid) -> Option<(ObjectGuid, String)>,
    virtual_realm_address: u32,
) -> Vec<WhoEntry> {
    filter_who_players_with_rbac_like_cpp(
        requester_guid,
        requester_team,
        u8::from(requester_is_gm),
        requester_is_gm,
        requester_is_gm,
        pkt,
        online,
        guild_lookup,
        virtual_realm_address,
    )
}

/// Exact RBAC-aware port of `WorldSession::HandleWhoOpcode` (`MiscHandler.cpp:147-155`),
/// separating `RBAC_PERM_TWO_SIDE_WHO_LIST` (`28`), `RBAC_PERM_WHO_SEE_ALL_SEC_LEVELS` (`35`),
/// and `Player::IsVisibleGloballyFor`.
#[allow(clippy::too_many_arguments)]
pub fn filter_who_players_with_rbac_like_cpp(
    requester_guid: ObjectGuid,
    requester_team: u8,
    requester_security: u8,
    can_two_side_who_list: bool,
    can_see_all_sec_levels: bool,
    pkt: &WhoRequestPkt,
    online: &[OnlineWhoPlayerSnapshotLikeCpp],
    guild_lookup: impl Fn(ObjectGuid) -> Option<(ObjectGuid, String)>,
    virtual_realm_address: u32,
) -> Vec<WhoEntry> {
    if pkt.areas.len() > MAX_WHO_AREAS_LIKE_CPP || pkt.request.words.len() > MAX_WHO_WORDS_LIKE_CPP
    {
        return Vec::new();
    }
    let min_level = pkt.request.min_level.max(0) as u8;
    let max_level = if pkt.request.max_level >= 80 {
        u8::MAX
    } else {
        pkt.request.max_level.clamp(0, i32::from(u8::MAX)) as u8
    };
    let name_filter = pkt.request.name.to_lowercase();
    let guild_filter = pkt.request.guild.to_lowercase();
    let words: Vec<String> = pkt
        .request
        .words
        .iter()
        .map(|w| w.to_lowercase())
        .filter(|w| !w.is_empty())
        .collect();

    let mut entries = Vec::new();
    for player in online {
        if !player.is_in_world {
            continue;
        }
        // C++ `MiscHandler.cpp:148`: `RBAC_PERM_TWO_SIDE_WHO_LIST`.
        if !can_two_side_who_list && race_team_id(player.race) != requester_team {
            continue;
        }
        // C++ `MiscHandler.cpp:152`: `RBAC_PERM_WHO_SEE_ALL_SEC_LEVELS` + `IsVisibleGloballyFor`.
        let target_is_staff =
            player.security > DEFAULT_GM_LEVEL_IN_WHO_LIST_LIKE_CPP || player.is_gm;
        if !can_see_all_sec_levels && target_is_staff && player.guid != requester_guid {
            continue;
        }
        if !is_visible_globally_for_like_cpp(
            player.guid,
            player.is_gm_visible,
            player.security,
            requester_guid,
            requester_security,
        ) {
            continue;
        }
        if player.level < min_level || player.level > max_level {
            continue;
        }
        if !class_mask_matches(pkt.request.class_filter, player.class) {
            continue;
        }
        if !race_mask_matches(pkt.request.race_filter, player.race) {
            continue;
        }
        if !pkt.areas.is_empty() && !pkt.areas.contains(&(player.zone_id as i32)) {
            continue;
        }
        let lower_name = player.name.to_lowercase();
        if !name_filter.is_empty() {
            let name_ok = if pkt.request.exact_name {
                lower_name == name_filter
            } else {
                lower_name.contains(&name_filter)
            };
            if !name_ok {
                continue;
            }
        }
        let (guild_guid, guild_name) =
            guild_lookup(player.guid).unwrap_or((ObjectGuid::EMPTY, String::new()));
        let lower_guild = guild_name.to_lowercase();
        if !guild_filter.is_empty() && !lower_guild.contains(&guild_filter) {
            continue;
        }
        if !words.is_empty()
            && !words
                .iter()
                .any(|w| lower_name.contains(w) || lower_guild.contains(w))
        {
            continue;
        }

        let guild_vrealm = if guild_guid.is_empty() {
            0
        } else {
            virtual_realm_address
        };
        entries.push(WhoEntry {
            player_data: PlayerGuidLookupData {
                is_deleted: false,
                account_id: ObjectGuid::new(
                    (HighGuid::WowAccount as i64) << 58,
                    i64::from(player.account_id),
                ),
                bnet_account_id: ObjectGuid::new(
                    (HighGuid::BNetAccount as i64) << 58,
                    i64::from(player.battlenet_account_id),
                ),
                guid_actual: player.guid,
                guild_club_member_id: 0,
                virtual_realm_address,
                race: player.race,
                sex: player.sex,
                class: player.class,
                level: player.level,
                name: player.name.clone(),
                declined_names: Default::default(),
            },
            guild_guid,
            guild_virtual_realm_address: guild_vrealm,
            area_id: player.zone_id as i32,
            guild_name,
            is_gm: player.is_gm,
        });

        if entries.len() >= MAX_WHO_RESULTS_LIKE_CPP {
            break;
        }
    }
    entries
}

impl<'a> GuildHandlerCxLikeCpp<'a> {
    /// `CMSG_WHO` (`0x3683`, `MiscHandler.cpp:85-238`).
    pub async fn handle_who(&mut self, mut pkt: WorldPacket) {
        let req = match WhoRequestPkt::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "WhoRequestPkt parse failed: {error}"
                );
                return;
            }
        };
        if req.areas.len() > MAX_WHO_AREAS_LIKE_CPP
            || req.request.words.len() > MAX_WHO_WORDS_LIKE_CPP
        {
            return;
        }
        let Some(requester_guid) = self.hub.shared().core.player_guid() else {
            return;
        };
        let shared = self.hub.shared();
        let requester_security = shared.core.security;
        let can_two_side_who = shared.has_rbac_permission_like_cpp(RBAC_PERM_TWO_SIDE_WHO_LIST);
        let can_see_all_sec = shared.has_rbac_permission_like_cpp(RBAC_PERM_WHO_SEE_ALL_SEC_LEVELS);
        let realm_id = shared.core.realm_id;
        let vrealm = shared.core.virtual_realm_address();
        let online = online_who_players_from_core_like_cpp(shared.core);
        let requester_team = online
            .iter()
            .find(|p| p.guid == requester_guid)
            .map_or(0, |p| race_team_id(p.race));
        let guild_reg = shared.core.directory.guild_registry.clone();
        let entries = filter_who_players_with_rbac_like_cpp(
            requester_guid,
            requester_team,
            requester_security,
            can_two_side_who,
            can_see_all_sec,
            &req,
            &online,
            |guid| {
                let reg = guild_reg.as_ref()?;
                let g = reg.get_by_player(&guid)?;
                Some((g.guid(realm_id), g.name.clone()))
            },
            vrealm,
        );
        self.hub.shared().core.send_packet_realm(&WhoResponsePkt {
            request_id: req.request_id,
            entries,
        });
    }

    /// `CMSG_WHO_IS` (`0x3682`, `MiscHandler.cpp:805-850`).
    pub async fn handle_who_is(&mut self, mut pkt: WorldPacket) {
        let req = match WhoIsRequest::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "WhoIsRequest parse failed: {error}"
                );
                return;
            }
        };
        // C++ `RBAC_PERM_OPCODE_WHOIS` (`43`, `MiscHandler.cpp:810`).
        if !self
            .hub
            .shared()
            .has_rbac_permission_like_cpp(RBAC_PERM_OPCODE_WHOIS)
            || req.char_name.is_empty()
        {
            return;
        }
        let online = online_who_players_from_core_like_cpp(self.hub.shared().core);
        let Some(target) = online
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(&req.char_name))
        else {
            return;
        };
        let account_name = format!("account#{}", target.account_id);
        self.hub
            .shared()
            .core
            .send_packet_realm(&WhoIsResponse { account_name });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wow_packet::packets::who::WhoRequest;

    fn sample_player(
        low: i64,
        name: &str,
        race: u8,
        class: u8,
        level: u8,
        zone_id: u32,
        is_gm: bool,
    ) -> OnlineWhoPlayerSnapshotLikeCpp {
        OnlineWhoPlayerSnapshotLikeCpp {
            guid: ObjectGuid::create_player(0, low),
            account_id: low as u32,
            battlenet_account_id: 0,
            recruiter_id: 0,
            name: name.into(),
            locale: "enUS".into(),
            race,
            sex: 0,
            class,
            level,
            map_id: 0,
            instance_id: 0,
            zone_id,
            position: wow_core::Position::default(),
            is_gm,
            is_gm_visible: true,
            security: u8::from(is_gm),
            can_see_all_sec_levels_in_who: is_gm,
            can_two_side_who_list: is_gm,
            is_afk: false,
            is_dnd: false,
            is_in_world: true,
        }
    }

    #[test]
    fn who_filter_enforces_team_level_class_zone_gm_and_name_rules_like_cpp() {
        let req_guid = ObjectGuid::create_player(0, 1);
        let online = vec![
            sample_player(1, "Arthas", 1, 2, 80, 1519, false), // Human Paladin lvl 80 Stormwind
            sample_player(2, "Jaina", 1, 8, 80, 1519, false),  // Human Mage lvl 80 Stormwind
            sample_player(3, "Thrall", 2, 7, 80, 1637, false), // Orc Shaman lvl 80 Orgrimmar
            sample_player(4, "Admin", 1, 1, 80, 1519, true),   // Alliance GM
        ];

        // Non-GM Alliance query: sees Arthas & Jaina, NOT Thrall (Horde) and NOT Admin (GM).
        let pkt = WhoRequestPkt {
            areas: vec![1519],
            request: WhoRequest {
                min_level: 70,
                max_level: 80,
                race_filter: -1,
                class_filter: -1,
                ..WhoRequest::default()
            },
            request_id: 1,
            ..WhoRequestPkt::default()
        };
        let res = filter_who_players_like_cpp(req_guid, 0, false, &pkt, &online, |_| None, 1);
        let names: Vec<&str> = res.iter().map(|e| e.player_data.name.as_str()).collect();
        assert_eq!(names, vec!["Arthas", "Jaina"]);

        // GM query without area restriction sees both factions and GMs.
        let gm_pkt = WhoRequestPkt {
            areas: Vec::new(),
            request: WhoRequest {
                min_level: 1,
                max_level: 80,
                race_filter: -1,
                class_filter: -1,
                ..WhoRequest::default()
            },
            request_id: 2,
            ..WhoRequestPkt::default()
        };
        let gm_res = filter_who_players_like_cpp(req_guid, 0, true, &gm_pkt, &online, |_| None, 1);
        assert_eq!(gm_res.len(), 4);

        // Class mask filter: Mage only (1 << 8).
        let mage_pkt = WhoRequestPkt {
            request: WhoRequest {
                min_level: 1,
                max_level: 80,
                race_filter: -1,
                class_filter: 1 << 8,
                ..WhoRequest::default()
            },
            ..WhoRequestPkt::default()
        };
        let mage_res =
            filter_who_players_like_cpp(req_guid, 0, false, &mage_pkt, &online, |_| None, 1);
        assert_eq!(mage_res.len(), 1);
        assert_eq!(mage_res[0].player_data.name, "Jaina");
    }
}
