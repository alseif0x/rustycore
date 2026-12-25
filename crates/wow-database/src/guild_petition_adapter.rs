// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! MariaDB persistence operations for Guild Charter Petitions and Tabard Emblem
//! copper transactions (Part-2 Wave P2.214 / #48).
//!
//! C++ anchors (`/home/server/woltk-trinity-legacy`):
//! - `Petitions/PetitionMgr.cpp` (`LoadPetitions`, `LoadSignatures`, `AddPetition`,
//!   `RemovePetition`, `RemovePetitionsByOwner`, `RemoveSignaturesBySigner`,
//!   `Petition::AddSignature`, `Petition::UpdateName`)
//! - `Handlers/PetitionsHandler.cpp` (`HandlePetitionBuy`, `HandleTurnInPetition`)
//! - `Guilds/Guild.cpp` (`HandleSetEmblem`)

use wow_persistence::{
    BuyGuildPetitionPersistRequestLikeCpp, GuildPersistenceOutcomeLikeCpp,
    LoadedPetitionRowLikeCpp, LoadedPetitionSignatureRowLikeCpp, LoadedPetitionSnapshotLikeCpp,
    SaveGuildEmblemPersistRequestLikeCpp, TurnInGuildPetitionPersistRequestLikeCpp,
};

use crate::guild_adapter::{
    MariaDbGuildPersistenceAdapterLikeCpp, get_string, get_u64, push_event_log,
    push_rank_and_bank_rights, stmt,
};
use crate::{CharStatements, PreparedStatement};

const LOAD_PETITIONS_SQL: &str =
    "SELECT CAST(p.petitionguid AS UNSIGNED), CAST(p.ownerguid AS UNSIGNED), \
     CAST(COALESCE(c.account, 0) AS UNSIGNED), CAST(COALESCE(c.race, 1) AS UNSIGNED), p.name \
     FROM petition p \
     LEFT JOIN characters c ON c.guid = p.ownerguid \
     ORDER BY p.petitionguid ASC";

const LOAD_PETITION_SIGNATURES_SQL: &str =
    "SELECT CAST(ps.petitionguid AS UNSIGNED), CAST(ps.ownerguid AS UNSIGNED), \
     CAST(ps.playerguid AS UNSIGNED), CAST(ps.player_account AS UNSIGNED), \
     COALESCE(c.name, ''), CAST(COALESCE(c.level, 1) AS UNSIGNED), \
     CAST(COALESCE(c.race, 1) AS UNSIGNED), CAST(COALESCE(c.class, 1) AS UNSIGNED), \
     CAST(COALESCE(c.gender, 0) AS UNSIGNED), CAST(COALESCE(c.zone, 0) AS UNSIGNED), \
     CAST(COALESCE(c.logout_time, 0) AS UNSIGNED) \
     FROM petition_sign ps \
     LEFT JOIN characters c ON c.guid = ps.playerguid \
     ORDER BY ps.petitionguid ASC, ps.playerguid ASC";

pub(crate) async fn load_all_petitions_like_cpp(
    adapter: &MariaDbGuildPersistenceAdapterLikeCpp,
) -> Result<LoadedPetitionSnapshotLikeCpp, String> {
    let pool = adapter.char_db.pool();
    let mut snap = LoadedPetitionSnapshotLikeCpp::default();

    let rows = sqlx::query(LOAD_PETITIONS_SQL)
        .fetch_all(pool)
        .await
        .map_err(|e| format!("load petition: {e}"))?;
    for row in rows {
        snap.petitions.push(LoadedPetitionRowLikeCpp {
            petition_guid_low: get_u64(&row, 0),
            owner_guid_low: get_u64(&row, 1),
            owner_account_id: get_u64(&row, 2) as u32,
            owner_race: get_u64(&row, 3) as u8,
            name: get_string(&row, 4),
        });
    }

    let sig_rows = sqlx::query(LOAD_PETITION_SIGNATURES_SQL)
        .fetch_all(pool)
        .await
        .map_err(|e| format!("load petition_sign: {e}"))?;
    for row in sig_rows {
        snap.signatures.push(LoadedPetitionSignatureRowLikeCpp {
            petition_guid_low: get_u64(&row, 0),
            owner_guid_low: get_u64(&row, 1),
            player_guid_low: get_u64(&row, 2),
            player_account_id: get_u64(&row, 3) as u32,
            name: get_string(&row, 4),
            level: get_u64(&row, 5) as u8,
            race_id: get_u64(&row, 6) as u8,
            class_id: get_u64(&row, 7) as u8,
            gender: get_u64(&row, 8) as u8,
            zone_id: get_u64(&row, 9) as u32,
            logout_time: get_u64(&row, 10),
        });
    }

    Ok(snap)
}

pub(crate) async fn buy_guild_petition_like_cpp(
    adapter: &MariaDbGuildPersistenceAdapterLikeCpp,
    request: BuyGuildPetitionPersistRequestLikeCpp,
) -> GuildPersistenceOutcomeLikeCpp {
    let mut stmts: Vec<PreparedStatement> = Vec::with_capacity(
        4 + request.stale_petition_guids_low.len().saturating_mul(2),
    );
    for stale_guid_low in request.stale_petition_guids_low {
        stmts.push(stmt(CharStatements::DEL_PETITION_BY_GUID, |s| {
            s.set_u64(0, stale_guid_low);
        }));
        stmts.push(stmt(CharStatements::DEL_PETITION_SIGNATURE_BY_GUID, |s| {
            s.set_u64(0, stale_guid_low);
        }));
    }
    stmts.push(stmt(CharStatements::UPD_CHAR_MONEY, |s| {
        s.set_u64(0, request.new_money);
        s.set_u64(1, request.owner_guid_low);
    }));
    stmts.push(stmt(CharStatements::INS_ITEM_INSTANCE, |s| {
        s.set_u64(0, request.petition_guid_low);
        s.set_u32(1, request.item_entry);
        s.set_u64(2, request.owner_guid_low);
        s.set_u32(3, 1);
        s.set_u32(4, 0);
    }));
    stmts.push(stmt(CharStatements::REP_CHAR_INVENTORY_ITEM, |s| {
        s.set_u64(0, request.owner_guid_low);
        s.set_u64(1, request.bag_db_guid);
        s.set_u8(2, request.slot);
        s.set_u64(3, request.petition_guid_low);
    }));
    stmts.push(stmt(CharStatements::INS_PETITION, |s| {
        s.set_u64(0, request.owner_guid_low);
        s.set_u64(1, request.petition_guid_low);
        s.set_string(2, &request.name);
    }));
    adapter.commit_statements(stmts).await
}

pub(crate) async fn delete_petition_by_guid_like_cpp(
    adapter: &MariaDbGuildPersistenceAdapterLikeCpp,
    petition_guid_low: u64,
) -> GuildPersistenceOutcomeLikeCpp {
    let stmts = vec![
        stmt(CharStatements::DEL_PETITION_BY_GUID, |s| {
            s.set_u64(0, petition_guid_low);
        }),
        stmt(CharStatements::DEL_PETITION_SIGNATURE_BY_GUID, |s| {
            s.set_u64(0, petition_guid_low);
        }),
    ];
    adapter.commit_statements(stmts).await
}

pub(crate) async fn delete_petitions_by_owner_like_cpp(
    adapter: &MariaDbGuildPersistenceAdapterLikeCpp,
    owner_guid_low: u64,
) -> GuildPersistenceOutcomeLikeCpp {
    let stmts = vec![
        stmt(CharStatements::DEL_PETITION_BY_OWNER, |s| {
            s.set_u64(0, owner_guid_low);
        }),
        stmt(CharStatements::DEL_PETITION_SIGNATURE_BY_OWNER, |s| {
            s.set_u64(0, owner_guid_low);
        }),
    ];
    adapter.commit_statements(stmts).await
}

pub(crate) async fn insert_petition_signature_like_cpp(
    adapter: &MariaDbGuildPersistenceAdapterLikeCpp,
    owner_guid_low: u64,
    petition_guid_low: u64,
    signer_guid_low: u64,
    signer_account_id: u32,
) -> GuildPersistenceOutcomeLikeCpp {
    let stmts = vec![stmt(CharStatements::INS_PETITION_SIGNATURE, |s| {
        s.set_u64(0, owner_guid_low);
        s.set_u64(1, petition_guid_low);
        s.set_u64(2, signer_guid_low);
        s.set_u32(3, signer_account_id);
    })];
    adapter.commit_statements(stmts).await
}

pub(crate) async fn delete_signatures_by_signer_like_cpp(
    adapter: &MariaDbGuildPersistenceAdapterLikeCpp,
    signer_guid_low: u64,
) -> GuildPersistenceOutcomeLikeCpp {
    let stmts = vec![stmt(CharStatements::DEL_ALL_PETITION_SIGNATURES, |s| {
        s.set_u64(0, signer_guid_low);
    })];
    adapter.commit_statements(stmts).await
}

pub(crate) async fn update_petition_name_like_cpp(
    adapter: &MariaDbGuildPersistenceAdapterLikeCpp,
    petition_guid_low: u64,
    new_name: String,
) -> GuildPersistenceOutcomeLikeCpp {
    let stmts = vec![stmt(CharStatements::UPD_PETITION_NAME, |s| {
        s.set_string(0, &new_name);
        s.set_u64(1, petition_guid_low);
    })];
    adapter.commit_statements(stmts).await
}

pub(crate) async fn turn_in_guild_petition_like_cpp(
    adapter: &MariaDbGuildPersistenceAdapterLikeCpp,
    request: TurnInGuildPetitionPersistRequestLikeCpp,
) -> GuildPersistenceOutcomeLikeCpp {
    let guild_id = request.guild_create.guild_id;
    let mut stmts = vec![
        stmt(CharStatements::DEL_CHAR_INVENTORY_BY_ITEM, |s| {
            s.set_u64(0, request.petition_guid_low);
        }),
        stmt(CharStatements::DEL_ITEM_INSTANCE, |s| {
            s.set_u64(0, request.petition_guid_low);
        }),
        stmt(CharStatements::DEL_PETITION_BY_GUID, |s| {
            s.set_u64(0, request.petition_guid_low);
        }),
        stmt(CharStatements::DEL_PETITION_SIGNATURE_BY_GUID, |s| {
            s.set_u64(0, request.petition_guid_low);
        }),
        stmt(CharStatements::DEL_GUILD_RANKS, |s| {
            s.set_u64(0, guild_id);
        }),
        stmt(CharStatements::DEL_GUILD_BANK_RIGHTS, |s| {
            s.set_u64(0, guild_id);
        }),
        stmt(CharStatements::INS_GUILD, |s| {
            s.set_u64(0, guild_id);
            s.set_string(1, &request.guild_create.name);
            s.set_u64(2, request.guild_create.leader_guid_low);
            s.set_u8(3, 0);
            s.set_u8(4, 0);
            s.set_u8(5, 0);
            s.set_u8(6, 0);
            s.set_u8(7, 0);
            s.set_string(8, "");
            s.set_string(9, "");
            s.set_u64(10, request.guild_create.created_date);
            s.set_u64(11, 0);
        }),
    ];
    for rank in &request.guild_create.ranks {
        push_rank_and_bank_rights(&mut stmts, guild_id, rank);
    }
    stmts.push(stmt(CharStatements::INS_GUILD_MEMBER, |s| {
        s.set_u64(0, guild_id);
        s.set_u64(1, request.guild_create.leader_guid_low);
        s.set_u8(2, 0);
    }));
    for (signer_guid_low, rank_id, ev) in request.signers {
        stmts.push(stmt(CharStatements::INS_GUILD_MEMBER, |s| {
            s.set_u64(0, guild_id);
            s.set_u64(1, signer_guid_low);
            s.set_u8(2, rank_id);
        }));
        push_event_log(&mut stmts, guild_id, ev);
    }
    adapter.commit_statements(stmts).await
}

pub(crate) async fn save_guild_emblem_with_money_like_cpp(
    adapter: &MariaDbGuildPersistenceAdapterLikeCpp,
    request: SaveGuildEmblemPersistRequestLikeCpp,
) -> GuildPersistenceOutcomeLikeCpp {
    let stmts = vec![
        stmt(CharStatements::UPD_CHAR_MONEY, |s| {
            s.set_u64(0, request.new_money);
            s.set_u64(1, request.player_guid_low);
        }),
        stmt(CharStatements::UPD_GUILD_EMBLEM_INFO, |s| {
            s.set_u8(0, request.style as u8);
            s.set_u8(1, request.color as u8);
            s.set_u8(2, request.border_style as u8);
            s.set_u8(3, request.border_color as u8);
            s.set_u8(4, request.background_color as u8);
            s.set_u64(5, request.guild_id);
        }),
    ];
    adapter.commit_statements(stmts).await
}
