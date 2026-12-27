// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Pure C++ 3.4.3 `ChannelMgr` persistence codec, team mapping, and COMMIT-fenced
//! flush planning (`ChannelMgr.cpp:40-158`, `Channel.cpp:63-155`, Wave P2.227 / `#48`).

use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::Ordering;

use wow_core::ObjectGuid;

use crate::channel::{
    ChannelAddonSayOutcomeLikeCpp, ChannelKey, ChannelRegistry, ChannelStateLikeCpp, channel_flags,
    chat_notify,
};

/// C++ `Team::ALLIANCE` (`SharedDefines.h`).
pub const CPP_TEAM_ALLIANCE_LIKE_CPP: u32 = 469;
/// C++ `Team::HORDE` (`SharedDefines.h`).
pub const CPP_TEAM_HORDE_LIKE_CPP: u32 = 67;

/// Map RustyCore channel `team_mask` (`1 = Alliance`, `2 = Horde`, `0 = Shared`) to
/// C++ `characters.channels.team` (`ALLIANCE = 469`, `HORDE = 67`).
#[must_use]
pub const fn team_mask_to_cpp_team_like_cpp(team_mask: u8) -> u32 {
    match team_mask {
        2 => CPP_TEAM_HORDE_LIKE_CPP,
        _ => CPP_TEAM_ALLIANCE_LIKE_CPP,
    }
}

/// Map C++ `characters.channels.team` (`469` / `67`) to RustyCore `team_mask`, matching
/// `ChannelMgr::ForTeam` (`ChannelMgr.cpp:114-129`). Returns `None` for invalid teams
/// unless `cross_faction_channels` (`AllowTwoSide.Interaction.Channel`) is enabled.
#[must_use]
pub const fn cpp_team_to_team_mask_like_cpp(team: u32, cross_faction_channels: bool) -> Option<u8> {
    if cross_faction_channels {
        return Some(1);
    }
    match team {
        CPP_TEAM_ALLIANCE_LIKE_CPP => Some(1),
        CPP_TEAM_HORDE_LIKE_CPP => Some(2),
        _ => None,
    }
}

/// Encode banned `ObjectGuid`s into the space-delimited 128-bit hex format written by
/// C++ `Channel::UpdateChannelInDB` (`Channel.cpp:127-129`: `guid.ToHexString() << ' '`).
/// Sorted deterministically by `(high, low)` for stable SQL writes and tests.
#[must_use]
pub fn encode_channel_banned_list_like_cpp(banned: &HashSet<ObjectGuid>) -> String {
    if banned.is_empty() {
        return String::new();
    }
    let mut guids: Vec<(u64, u64)> = banned
        .iter()
        .filter(|g| !g.is_empty())
        .map(|g| (g.high_value() as u64, g.low_value() as u64))
        .collect();
    guids.sort_unstable();
    let mut out = String::with_capacity(guids.len() * 35);
    for (high, low) in guids {
        use std::fmt::Write as _;
        let _ = write!(out, "0x{high:016X}{low:016X} ");
    }
    out
}

/// Decode space-delimited 128-bit hex `ObjectGuid`s stored in `characters.channels.bannedList`
/// (`Channel.cpp:76-94`).
///
/// **Explicit C++ Bug-Fix Contract (`Channel.cpp:80`):**
/// C++ TrinityCore 3.4.3 wrote `if (guid.size() > 2 && guid.substr(0, 2) == "0x") guid.remove_suffix(2);`
/// — a typo that stripped the last two hex characters instead of the leading `"0x"`,
/// corrupting every `"0x..."`-prefixed ban entry reloaded from MariaDB. RustyCore
/// intentionally fixes this by stripping the leading `"0x"`/`"0X"` prefix (`strip_prefix`)
/// while continuing to accept legacy unprefixed 32-hex-digit GUIDs.
#[must_use]
pub fn decode_channel_banned_list_like_cpp(banned_list: &str) -> HashSet<ObjectGuid> {
    let mut out = HashSet::new();
    for raw in banned_list.split(' ') {
        let token = raw.trim();
        if token.is_empty() {
            continue;
        }
        let hex = token
            .strip_prefix("0x")
            .or_else(|| token.strip_prefix("0X"))
            .unwrap_or(token);
        if hex.len() != 32 || !hex.is_ascii() {
            continue;
        }
        let Ok(high) = u64::from_str_radix(&hex[..16], 16) else {
            continue;
        };
        let Ok(low) = u64::from_str_radix(&hex[16..32], 16) else {
            continue;
        };
        let mut raw_bytes = [0u8; 16];
        raw_bytes[..8].copy_from_slice(&low.to_le_bytes());
        raw_bytes[8..].copy_from_slice(&high.to_le_bytes());
        let guid = ObjectGuid::from_raw_bytes(&raw_bytes);
        if !guid.is_empty() {
            out.insert(guid);
        }
    }
    out
}

/// Input row passed to `ChannelRegistry::hydrate_custom_channel_rows_like_cpp`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HydratedCustomChannelInputLikeCpp {
    pub name: String,
    pub team: u32,
    pub announce: bool,
    pub ownership: bool,
    pub password: String,
    pub banned_list: String,
}

/// Outcome of `ChannelRegistry::hydrate_custom_channel_rows_like_cpp`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChannelHydrationOutcomeLikeCpp {
    pub loaded_count: usize,
    /// Invalid rows (empty name or invalid `team`) that C++ deletes via `CHAR_DEL_CHANNEL`.
    pub invalid_rows_to_delete: Vec<(String, u32)>,
}

/// Dirty custom channel row planned for `CHAR_UPD_CHANNEL`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedChannelUpsertLikeCpp {
    pub name: String,
    pub team: u32,
    pub announce: bool,
    pub ownership: bool,
    pub password: String,
    pub banned_list: String,
}

/// Active custom channel key planned for `CHAR_UPD_CHANNEL_USAGE`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedChannelUsageLikeCpp {
    pub name: String,
    pub team: u32,
}

/// Race-free COMMIT-fence token pairing a channel key with the dirty generation
/// snapshot that was serialized for the DB transaction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelDbCommitTokenLikeCpp {
    pub team_mask: u8,
    pub normalized_name: String,
    pub flushed_dirty_generation: Option<u64>,
}

/// Snapshot produced by `ChannelRegistry::plan_due_db_updates_like_cpp`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChannelDbUpdatePlanLikeCpp {
    pub upserts: Vec<PlannedChannelUpsertLikeCpp>,
    pub usage_updates: Vec<PlannedChannelUsageLikeCpp>,
    pub commit_tokens: Vec<ChannelDbCommitTokenLikeCpp>,
}

impl ChannelDbUpdatePlanLikeCpp {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.upserts.is_empty() && self.usage_updates.is_empty()
    }
}

impl ChannelRegistry {
    /// Hydrate persisted custom channels loaded from `characters.channels` at startup
    /// (`ChannelMgr::LoadFromDB`, `ChannelMgr.cpp:40-112`). Loaded rows start clean (`dirty = false`).
    pub fn hydrate_custom_channel_rows_like_cpp(
        &self,
        realm_id: u16,
        cross_faction_channels: bool,
        rows: &[HydratedCustomChannelInputLikeCpp],
    ) -> ChannelHydrationOutcomeLikeCpp {
        let mut outcome = ChannelHydrationOutcomeLikeCpp::default();
        for row in rows {
            let trimmed = row.name.trim();
            if trimmed.is_empty() {
                outcome
                    .invalid_rows_to_delete
                    .push((row.name.clone(), row.team));
                continue;
            }
            let Some(team_mask) = cpp_team_to_team_mask_like_cpp(row.team, cross_faction_channels)
            else {
                outcome
                    .invalid_rows_to_delete
                    .push((row.name.clone(), row.team));
                continue;
            };
            let key = Self::normalize_key(team_mask, trimmed);
            let banned = decode_channel_banned_list_like_cpp(&row.banned_list);
            let counter = self.next_counter.fetch_add(1, Ordering::Relaxed);
            let guid =
                ObjectGuid::create_chat_channel(realm_id, false, false, 0, team_mask, counter);
            let state = ChannelStateLikeCpp {
                guid,
                name: trimmed.to_owned(),
                chat_channel_id: 0,
                flags: channel_flags::CUSTOM,
                team_mask,
                password: row.password.clone(),
                announce: row.announce,
                ownership: row.ownership,
                dirty: false,
                dirty_generation: 0,
                next_activity_update_secs: 0,
                owner_guid: None,
                members: BTreeMap::new(),
                banned,
            };
            if let Some(prev) = self.channels.insert(key.clone(), state) {
                self.by_guid.remove(&prev.guid);
            }
            self.by_guid.insert(guid, key);
            outcome.loaded_count += 1;
        }
        outcome
    }

    /// Plan custom-channel DB writes due at `now_unix_secs` (`ChannelMgr::SaveToDB` /
    /// `Channel::UpdateChannelInDB`, `Channel.cpp:122-155`) without mutating live state.
    #[must_use]
    pub fn plan_due_db_updates_like_cpp(&self, now_unix_secs: i64) -> ChannelDbUpdatePlanLikeCpp {
        let mut plan = ChannelDbUpdatePlanLikeCpp::default();
        for entry in &self.channels {
            let key = entry.key();
            let ch = entry.value();
            if !ch.is_custom() {
                continue;
            }
            let cpp_team = team_mask_to_cpp_team_like_cpp(ch.team_mask);
            if ch.dirty {
                plan.upserts.push(PlannedChannelUpsertLikeCpp {
                    name: ch.name.clone(),
                    team: cpp_team,
                    announce: ch.announce,
                    ownership: ch.ownership,
                    password: ch.password.clone(),
                    banned_list: encode_channel_banned_list_like_cpp(&ch.banned),
                });
                plan.commit_tokens.push(ChannelDbCommitTokenLikeCpp {
                    team_mask: key.team_mask,
                    normalized_name: key.normalized_name.clone(),
                    flushed_dirty_generation: Some(ch.dirty_generation),
                });
            } else if ch.next_activity_update_secs <= now_unix_secs && !ch.members.is_empty() {
                plan.usage_updates.push(PlannedChannelUsageLikeCpp {
                    name: ch.name.clone(),
                    team: cpp_team,
                });
                plan.commit_tokens.push(ChannelDbCommitTokenLikeCpp {
                    team_mask: key.team_mask,
                    normalized_name: key.normalized_name.clone(),
                    flushed_dirty_generation: None,
                });
            }
        }
        plan
    }

    /// Apply COMMIT-fenced DB save completion (`Channel.cpp:153-154`): clears `dirty` only if
    /// no concurrent mutation incremented `dirty_generation`, and advances `next_activity_update_secs`.
    pub fn commit_db_updates_like_cpp(
        &self,
        tokens: &[ChannelDbCommitTokenLikeCpp],
        next_activity_update_secs: i64,
    ) {
        for token in tokens {
            let key = ChannelKey {
                team_mask: token.team_mask,
                normalized_name: token.normalized_name.clone(),
            };
            if let Some(mut ch) = self.channels.get_mut(&key) {
                if let Some(flushed_gen) = token.flushed_dirty_generation
                    && ch.dirty_generation == flushed_gen
                {
                    ch.dirty = false;
                }
                ch.next_activity_update_secs = next_activity_update_secs;
            }
        }
    }

    /// Update live custom-channel ownership (`cs_message.cpp:102-115`: `Channel::SetOwnership`).
    /// Returns `true` if a live channel matched `(team_mask, channel_name)`.
    pub fn set_ownership_by_name_like_cpp(
        &self,
        team_mask: u8,
        channel_name: &str,
        ownership: bool,
    ) -> bool {
        let key = Self::normalize_key(team_mask, channel_name);
        let Some(mut ch) = self.channels.get_mut(&key) else {
            return false;
        };
        ch.ownership = ownership;
        ch.mark_dirty_if_custom();
        true
    }

    /// Inspect custom-channel ownership flag for tests and GM diagnostics.
    #[must_use]
    pub fn channel_ownership_like_cpp(&self, team_mask: u8, channel_name: &str) -> Option<bool> {
        let key = Self::normalize_key(team_mask, channel_name);
        self.channels.get(&key).map(|ch| ch.ownership)
    }

    /// Resolve a joined channel for `ChatMsg::Channel` addon routing (`ChatHandler.cpp:555-563`,
    /// `ChannelMgr::GetChannelForPlayerByGuid`, `ChannelMgr::GetChannelForPlayerByNamePart`,
    /// `Channel::AddonSay` `Channel.cpp:731-777`).
    #[must_use]
    pub fn addon_say_for_player_like_cpp(
        &self,
        sender_guid: ObjectGuid,
        channel_guid: ObjectGuid,
        name_part: &str,
    ) -> Option<Result<ChannelAddonSayOutcomeLikeCpp, (String, i32, u8)>> {
        let eval_channel = |ch: &ChannelStateLikeCpp| {
            let member = ch.members.get(&sender_guid)?;
            if member.is_muted() {
                return Some(Err((
                    ch.name.clone(),
                    ch.chat_channel_id,
                    chat_notify::MUTED,
                )));
            }
            Some(Ok(ChannelAddonSayOutcomeLikeCpp {
                channel_guid: ch.guid,
                channel_name: ch.name.clone(),
                chat_channel_id: ch.chat_channel_id,
                sender_is_moderator: member.is_moderator(),
                recipients: ch.member_guids(),
            }))
        };

        if !channel_guid.is_empty() {
            let key = self.by_guid.get(&channel_guid)?.clone();
            let ch = self.channels.get(&key)?;
            return eval_channel(&ch);
        }

        let needle = name_part.trim().to_lowercase();
        let mut matches: Vec<(
            String,
            Result<ChannelAddonSayOutcomeLikeCpp, (String, i32, u8)>,
        )> = Vec::new();
        for entry in &self.channels {
            let ch = entry.value();
            if !ch.members.contains_key(&sender_guid) {
                continue;
            }
            if ch.name.to_lowercase().starts_with(&needle)
                && let Some(res) = eval_channel(ch)
            {
                matches.push((ch.name.to_lowercase(), res));
            }
        }
        matches.sort_by(|a, b| a.0.cmp(&b.0));
        matches.into_iter().next().map(|(_, res)| res)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn banned_list_codec_round_trips_and_fixes_cpp_0x_prefix_bug() {
        let a = ObjectGuid::create_player(1, 42);
        let b = ObjectGuid::create_player(1, 9001);
        let mut set = HashSet::new();
        set.insert(a);
        set.insert(b);

        let encoded = encode_channel_banned_list_like_cpp(&set);
        assert!(encoded.contains("0x"));
        assert!(encoded.ends_with(' '));
        let decoded = decode_channel_banned_list_like_cpp(&encoded);
        assert_eq!(decoded, set);

        // Legacy unprefixed 32-char hex entry + malformed token ignored.
        let unprefixed = format!(
            "{:016X}{:016X} garbage 0xshort 0x{:016x}{:016x}",
            a.high_value() as u64,
            a.low_value() as u64,
            b.high_value() as u64,
            b.low_value() as u64
        );
        assert_eq!(decode_channel_banned_list_like_cpp(&unprefixed), set);
    }

    #[test]
    fn cpp_team_mapping_matches_channel_mgr_for_team() {
        assert_eq!(
            team_mask_to_cpp_team_like_cpp(1),
            CPP_TEAM_ALLIANCE_LIKE_CPP
        );
        assert_eq!(team_mask_to_cpp_team_like_cpp(2), CPP_TEAM_HORDE_LIKE_CPP);
        assert_eq!(cpp_team_to_team_mask_like_cpp(469, false), Some(1));
        assert_eq!(cpp_team_to_team_mask_like_cpp(67, false), Some(2));
        assert_eq!(cpp_team_to_team_mask_like_cpp(999, false), None);
        assert_eq!(cpp_team_to_team_mask_like_cpp(67, true), Some(1));
    }
}
