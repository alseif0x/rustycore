//! Login database prepared statement definitions.
//!
//! These correspond to the `auth` database and the C++ `LoginDatabaseStatements`
//! enum (`src/server/database/Database/Implementation/LoginDatabase.h:23`).
//!
//! The header used to cite the C# `LoginStatements` enum; see the note in
//! `character.rs` for why that citation is not an authority.

use super::StatementDef;

/// Prepared statements for the login/auth database.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[allow(non_camel_case_types)]
pub enum LoginStatements {
    SEL_REALMLIST,
    DEL_EXPIRED_IP_BANS,
    UPD_EXPIRED_ACCOUNT_BANS,
    SEL_IP_INFO,
    INS_IP_AUTO_BANNED,
    SEL_ACCOUNT_BANNED_ALL,
    SEL_ACCOUNT_BANNED_BY_FILTER,
    SEL_ACCOUNT_BANNED_BY_USERNAME,
    DEL_ACCOUNT_BANNED,
    UPD_ACCOUNT_INFO_CONTINUED_SESSION,
    SEL_ACCOUNT_INFO_CONTINUED_SESSION,
    UPD_LOGON,
    SEL_ACCOUNT_ID_BY_NAME,
    SEL_ACCOUNT_LIST_BY_NAME,
    SEL_ACCOUNT_INFO_BY_NAME,
    SEL_ACCOUNT_LIST_BY_EMAIL,
    SEL_ACCOUNT_BY_IP,
    INS_IP_BANNED,
    DEL_IP_NOT_BANNED,
    SEL_IP_BANNED_ALL,
    SEL_IP_BANNED_BY_IP,
    SEL_ACCOUNT_BY_ID,
    INS_ACCOUNT_BANNED,
    UPD_ACCOUNT_NOT_BANNED,
    DEL_REALM_CHARACTERS,
    REP_REALM_CHARACTERS,
    SEL_SUM_REALM_CHARACTERS,
    INS_ACCOUNT,
    INS_REALM_CHARACTERS_INIT,
    UPD_EXPANSION,
    UPD_ACCOUNT_LOCK,
    UPD_ACCOUNT_LOCK_COUNTRY,
    INS_LOG,
    UPD_USERNAME,
    UPD_EMAIL,
    UPD_REG_EMAIL,
    UPD_MUTE_TIME,
    UPD_MUTE_TIME_LOGIN,
    UPD_LAST_IP,
    UPD_LAST_ATTEMPT_IP,
    UPD_ACCOUNT_ONLINE,
    UPD_ACCOUNT_OFFLINE,
    UPD_UPTIME_PLAYERS,
    DEL_OLD_LOGS,
    DEL_ACCOUNT_ACCESS,
    DEL_ACCOUNT_ACCESS_BY_REALM,
    INS_ACCOUNT_ACCESS,
    GET_ACCOUNT_ID_BY_USERNAME,
    GET_GMLEVEL_BY_REALMID,
    GET_USERNAME_BY_ID,
    SEL_CHECK_PASSWORD,
    SEL_CHECK_PASSWORD_BY_NAME,
    SEL_PINFO,
    SEL_PINFO_BANS,
    SEL_GM_ACCOUNTS,
    SEL_ACCOUNT_INFO,
    SEL_ACCOUNT_ACCESS_SECLEVEL_TEST,
    SEL_ACCOUNT_ACCESS,
    SEL_ACCOUNT_WHOIS,
    SEL_REALMLIST_SECURITY_LEVEL,
    DEL_ACCOUNT,
    SEL_AUTOBROADCAST,
    SEL_LAST_ATTEMPT_IP,
    SEL_LAST_IP,
    GET_EMAIL_BY_ID,
    INS_ALDL_IP_LOGGING,
    INS_FACL_IP_LOGGING,
    INS_CHAR_IP_LOGGING,
    INS_FALP_IP_LOGGING,
    SEL_ACCOUNT_ACCESS_BY_ID,
    SEL_RBAC_PERMISSIONS,
    SEL_RBAC_LINKED_PERMISSIONS,
    SEL_RBAC_DEFAULT_PERMISSIONS,
    SEL_RBAC_ACCOUNT_PERMISSIONS,
    SEL_CANNOT_EARN_ACHIEVEMENTS,
    INS_RBAC_ACCOUNT_PERMISSION,
    DEL_RBAC_ACCOUNT_PERMISSION,
    INS_ACCOUNT_MUTE,
    SEL_ACCOUNT_MUTE_INFO,
    DEL_ACCOUNT_MUTED,
    SEL_SECRET_DIGEST,
    INS_SECRET_DIGEST,
    DEL_SECRET_DIGEST,
    SEL_ACCOUNT_TOTP_SECRET,
    UPD_ACCOUNT_TOTP_SECRET,
    SEL_BNET_AUTHENTICATION,
    UPD_BNET_AUTHENTICATION,
    SEL_BNET_EXISTING_AUTHENTICATION,
    SEL_BNET_EXISTING_AUTHENTICATION_BY_ID,
    UPD_BNET_EXISTING_AUTHENTICATION,
    SEL_BNET_ACCOUNT_INFO,
    UPD_BNET_LAST_LOGIN_INFO,
    UPD_BNET_GAME_ACCOUNT_LOGIN_INFO,
    SEL_BNET_CHARACTER_COUNTS_BY_ACCOUNT_ID,
    SEL_BNET_CHARACTER_COUNTS_BY_BNET_ID,
    SEL_BNET_LAST_PLAYER_CHARACTERS,
    DEL_BNET_LAST_PLAYER_CHARACTERS,
    INS_BNET_LAST_PLAYER_CHARACTERS,
    INS_BNET_ACCOUNT,
    SEL_BNET_ACCOUNT_EMAIL_BY_ID,
    SEL_BNET_ACCOUNT_ID_BY_EMAIL,
    UPD_BNET_LOGON,
    SEL_BNET_CHECK_PASSWORD,
    SEL_BNET_CHECK_PASSWORD_BY_EMAIL,
    UPD_BNET_ACCOUNT_LOCK,
    UPD_BNET_ACCOUNT_LOCK_CONTRY,
    SEL_BNET_ACCOUNT_ID_BY_GAME_ACCOUNT,
    /// C++ Battle.net account-manager startup projection for game accounts.
    SEL_BNET_GAME_ACCOUNT_IDS,
    UPD_BNET_GAME_ACCOUNT_LINK,
    SEL_BNET_MAX_ACCOUNT_INDEX,
    SEL_BNET_GAME_ACCOUNT_LIST_SMALL,
    SEL_BNET_GAME_ACCOUNT_LIST,
    UPD_BNET_FAILED_LOGINS,
    INS_BNET_ACCOUNT_AUTO_BANNED,
    DEL_BNET_EXPIRED_ACCOUNT_BANNED,
    UPD_BNET_RESET_FAILED_LOGINS,
    SEL_LAST_CHAR_UNDELETE,
    UPD_LAST_CHAR_UNDELETE,
    SEL_ACCOUNT_TOYS,
    REP_ACCOUNT_TOYS,
    SEL_BATTLE_PETS,
    INS_BATTLE_PETS,
    DEL_BATTLE_PETS,
    DEL_BATTLE_PETS_BY_OWNER,
    UPD_BATTLE_PETS,
    SEL_BATTLE_PET_SLOTS,
    INS_BATTLE_PET_SLOTS,
    DEL_BATTLE_PET_SLOTS,
    INS_BATTLE_PET_DECLINED_NAME,
    DEL_BATTLE_PET_DECLINED_NAME,
    DEL_BATTLE_PET_DECLINED_NAME_BY_OWNER,
    SEL_BATTLE_PET_ADD_REQUEST,
    INS_BATTLE_PET_ADD_REQUEST,
    LOCK_BATTLE_PET_ACCOUNT_FENCE,
    SEL_ACCOUNT_HEIRLOOMS,
    REP_ACCOUNT_HEIRLOOMS,
    SEL_ACCOUNT_MOUNTS,
    REP_ACCOUNT_MOUNTS,
    SEL_BNET_ITEM_APPEARANCES,
    INS_BNET_ITEM_APPEARANCES,
    SEL_BNET_ITEM_FAVORITE_APPEARANCES,
    INS_BNET_ITEM_FAVORITE_APPEARANCE,
    DEL_BNET_ITEM_FAVORITE_APPEARANCE,
    SEL_BNET_TRANSMOG_ILLUSIONS,
    INS_BNET_TRANSMOG_ILLUSIONS,
}

impl StatementDef for LoginStatements {
    fn database() -> crate::persistence_trace::LogicalDatabase {
        crate::persistence_trace::LogicalDatabase::Login
    }

    #[allow(clippy::too_many_lines)]
    fn sql(self) -> &'static str {
        match self {
            Self::SEL_REALMLIST => {
                "SELECT id, name, address, localAddress, port, icon, flag, timezone, allowedSecurityLevel, population, gamebuild, Region, Battlegroup FROM realmlist WHERE flag <> 3 ORDER BY name"
            }
            Self::DEL_EXPIRED_IP_BANS => {
                "DELETE FROM ip_banned WHERE unbandate<>bandate AND unbandate<=UNIX_TIMESTAMP()"
            }
            Self::UPD_EXPIRED_ACCOUNT_BANS => {
                "UPDATE account_banned SET active = 0 WHERE active = 1 AND unbandate<>bandate AND unbandate<=UNIX_TIMESTAMP()"
            }
            Self::SEL_IP_INFO => {
                "SELECT unbandate > UNIX_TIMESTAMP() OR unbandate = bandate AS banned, NULL as country FROM ip_banned WHERE ip = ?"
            }
            Self::INS_IP_AUTO_BANNED => {
                "INSERT INTO ip_banned (ip, bandate, unbandate, bannedby, banreason) VALUES (?, UNIX_TIMESTAMP(), UNIX_TIMESTAMP()+?, 'Trinity Auth', 'Failed login autoban')"
            }
            Self::SEL_ACCOUNT_BANNED_ALL => {
                "SELECT account.id, username FROM account, account_banned WHERE account.id = account_banned.id AND active = 1 GROUP BY account.id"
            }
            Self::SEL_ACCOUNT_BANNED_BY_FILTER => {
                "SELECT account.id, username FROM account, account_banned WHERE account.id = account_banned.id AND active = 1 AND username LIKE CONCAT('%%', ?, '%%') GROUP BY account.id"
            }
            Self::SEL_ACCOUNT_BANNED_BY_USERNAME => {
                "SELECT account.id, username FROM account, account_banned WHERE account.id = account_banned.id AND active = 1 AND username = ? GROUP BY account.id"
            }
            Self::DEL_ACCOUNT_BANNED => "DELETE FROM account_banned WHERE id = ?",
            Self::UPD_ACCOUNT_INFO_CONTINUED_SESSION => {
                "UPDATE account SET session_key_bnet = ? WHERE id = ?"
            }
            Self::SEL_ACCOUNT_INFO_CONTINUED_SESSION => {
                "SELECT username, session_key_bnet FROM account WHERE id = ? AND LENGTH(session_key_bnet) = 40"
            }
            Self::UPD_LOGON => "UPDATE account SET salt = ?, verifier = ? WHERE id = ?",
            Self::SEL_ACCOUNT_ID_BY_NAME => "SELECT id FROM account WHERE username = ?",
            Self::SEL_ACCOUNT_LIST_BY_NAME => "SELECT id, username FROM account WHERE username = ?",
            Self::SEL_ACCOUNT_INFO_BY_NAME => concat!(
                "SELECT a.id, a.session_key_bnet, ba.last_ip, ba.locked, ba.lock_country, ",
                "a.expansion, a.mutetime, ba.locale, a.recruiter, a.os, a.timezone_offset, ",
                "ba.id, aa.SecurityLevel, ",
                "bab.unbandate > UNIX_TIMESTAMP() OR bab.unbandate = bab.bandate, ",
                "ab.unbandate > UNIX_TIMESTAMP() OR ab.unbandate = ab.bandate, r.id ",
                "FROM account a LEFT JOIN account r ON a.id = r.recruiter ",
                "LEFT JOIN battlenet_accounts ba ON a.battlenet_account = ba.id ",
                "LEFT JOIN account_access aa ON a.id = aa.AccountID AND aa.RealmID IN (-1, ?) ",
                "LEFT JOIN battlenet_account_bans bab ON ba.id = bab.id ",
                "LEFT JOIN account_banned ab ON a.id = ab.id AND ab.active = 1 ",
                "WHERE a.username = ? AND LENGTH(a.session_key_bnet) = 64 ",
                "ORDER BY aa.RealmID DESC LIMIT 1",
            ),
            Self::SEL_ACCOUNT_LIST_BY_EMAIL => "SELECT id, username FROM account WHERE email = ?",
            Self::SEL_ACCOUNT_BY_IP => "SELECT id, username FROM account WHERE last_ip = ?",
            Self::INS_IP_BANNED => {
                "INSERT INTO ip_banned (ip, bandate, unbandate, bannedby, banreason) VALUES (?, UNIX_TIMESTAMP(), UNIX_TIMESTAMP()+?, ?, ?)"
            }
            Self::DEL_IP_NOT_BANNED => "DELETE FROM ip_banned WHERE ip = ?",
            Self::SEL_IP_BANNED_ALL => {
                "SELECT ip, bandate, unbandate, bannedby, banreason FROM ip_banned WHERE (bandate = unbandate OR unbandate > UNIX_TIMESTAMP()) ORDER BY unbandate"
            }
            Self::SEL_IP_BANNED_BY_IP => {
                "SELECT ip, bandate, unbandate, bannedby, banreason FROM ip_banned WHERE (bandate = unbandate OR unbandate > UNIX_TIMESTAMP()) AND ip LIKE CONCAT('%%', ?, '%%') ORDER BY unbandate"
            }
            Self::SEL_ACCOUNT_BY_ID => "SELECT 1 FROM account WHERE id = ?",
            Self::INS_ACCOUNT_BANNED => {
                "INSERT INTO account_banned (id, bandate, unbandate, bannedby, banreason, active) VALUES (?, UNIX_TIMESTAMP(), UNIX_TIMESTAMP()+?, ?, ?, 1)"
            }
            Self::UPD_ACCOUNT_NOT_BANNED => {
                "UPDATE account_banned SET active = 0 WHERE id = ? AND active != 0"
            }
            Self::DEL_REALM_CHARACTERS => "DELETE FROM realmcharacters WHERE acctid = ?",
            Self::REP_REALM_CHARACTERS => {
                "REPLACE INTO realmcharacters (numchars, acctid, realmid) VALUES (?, ?, ?)"
            }
            Self::SEL_SUM_REALM_CHARACTERS => {
                "SELECT SUM(numchars) FROM realmcharacters WHERE acctid = ?"
            }
            Self::INS_ACCOUNT => {
                "INSERT INTO account(username, salt, verifier, reg_mail, email, joindate, battlenet_account, battlenet_index) VALUES(?, ?, ?, ?, ?, NOW(), ?, ?)"
            }
            Self::INS_REALM_CHARACTERS_INIT => {
                "INSERT INTO realmcharacters (realmid, acctid, numchars) SELECT realmlist.id, account.id, 0 FROM realmlist, account LEFT JOIN realmcharacters ON acctid = account.id WHERE acctid IS NULL"
            }
            Self::UPD_EXPANSION => "UPDATE account SET expansion = ? WHERE id = ?",
            Self::UPD_ACCOUNT_LOCK => "UPDATE account SET locked = ? WHERE id = ?",
            Self::UPD_ACCOUNT_LOCK_COUNTRY => "UPDATE account SET lock_country = ? WHERE id = ?",
            Self::INS_LOG => {
                "INSERT INTO logs (time, realm, type, level, string) VALUES (?, ?, ?, ?, ?)"
            }
            Self::UPD_USERNAME => "UPDATE account SET username = ? WHERE id = ?",
            Self::UPD_EMAIL => "UPDATE account SET email = ? WHERE id = ?",
            Self::UPD_REG_EMAIL => "UPDATE account SET reg_mail = ? WHERE id = ?",
            Self::UPD_MUTE_TIME => {
                "UPDATE account SET mutetime = ? , mutereason = ? , muteby = ? WHERE id = ?"
            }
            Self::UPD_MUTE_TIME_LOGIN => "UPDATE account SET mutetime = ? WHERE id = ?",
            Self::UPD_LAST_IP => "UPDATE account SET last_ip = ? WHERE username = ?",
            Self::UPD_LAST_ATTEMPT_IP => {
                "UPDATE account SET last_attempt_ip = ? WHERE username = ?"
            }
            Self::UPD_ACCOUNT_ONLINE => "UPDATE account SET online = 1 WHERE id = ?",
            Self::UPD_ACCOUNT_OFFLINE => "UPDATE account SET online = 0 WHERE id = ?",
            Self::UPD_UPTIME_PLAYERS => {
                "UPDATE uptime SET uptime = ?, maxplayers = ? WHERE realmid = ? AND starttime = ?"
            }
            Self::DEL_OLD_LOGS => "DELETE FROM logs WHERE (time + ?) < ? AND realm = ?",
            Self::DEL_ACCOUNT_ACCESS => "DELETE FROM account_access WHERE AccountID = ?",
            Self::DEL_ACCOUNT_ACCESS_BY_REALM => {
                "DELETE FROM account_access WHERE AccountID = ? AND (RealmID = ? OR RealmID = -1)"
            }
            Self::INS_ACCOUNT_ACCESS => {
                "INSERT INTO account_access (AccountID, SecurityLevel, RealmID) VALUES (?, ?, ?)"
            }
            Self::GET_ACCOUNT_ID_BY_USERNAME => "SELECT id FROM account WHERE username = ?",
            Self::GET_GMLEVEL_BY_REALMID => {
                "SELECT SecurityLevel FROM account_access WHERE AccountID = ? AND (RealmID = ? OR RealmID = -1) ORDER BY RealmID DESC"
            }
            Self::GET_USERNAME_BY_ID => "SELECT username FROM account WHERE id = ?",
            Self::SEL_CHECK_PASSWORD => "SELECT salt, verifier FROM account WHERE id = ?",
            Self::SEL_CHECK_PASSWORD_BY_NAME => {
                "SELECT salt, verifier FROM account WHERE username = ?"
            }
            Self::SEL_PINFO => concat!(
                "SELECT a.username, aa.SecurityLevel, a.email, a.reg_mail, a.last_ip, ",
                "DATE_FORMAT(a.last_login, '%Y-%m-%d %T'), a.mutetime, a.mutereason, ",
                "a.muteby, a.failed_logins, a.locked, a.OS ",
                "FROM account a LEFT JOIN account_access aa ON (a.id = aa.AccountID AND (aa.RealmID = ? OR aa.RealmID = -1)) ",
                "WHERE a.id = ?",
            ),
            Self::SEL_PINFO_BANS => {
                "SELECT unbandate, bandate = unbandate, bannedby, banreason FROM account_banned WHERE id = ? AND active ORDER BY bandate ASC LIMIT 1"
            }
            Self::SEL_GM_ACCOUNTS => {
                "SELECT a.username, aa.SecurityLevel FROM account a, account_access aa WHERE a.id = aa.AccountID AND aa.SecurityLevel >= ? AND (aa.RealmID = -1 OR aa.RealmID = ?)"
            }
            Self::SEL_ACCOUNT_INFO => {
                "SELECT a.username, a.last_ip, aa.SecurityLevel, a.expansion FROM account a LEFT JOIN account_access aa ON a.id = aa.AccountID WHERE a.id = ?"
            }
            Self::SEL_ACCOUNT_ACCESS_SECLEVEL_TEST => {
                "SELECT 1 FROM account_access WHERE AccountID = ? AND SecurityLevel > ?"
            }
            Self::SEL_ACCOUNT_ACCESS => {
                "SELECT a.id, aa.SecurityLevel, aa.RealmID FROM account a LEFT JOIN account_access aa ON a.id = aa.AccountID WHERE a.username = ?"
            }
            Self::SEL_ACCOUNT_WHOIS => "SELECT username, email, last_ip FROM account WHERE id = ?",
            Self::SEL_REALMLIST_SECURITY_LEVEL => {
                "SELECT allowedSecurityLevel from realmlist WHERE id = ?"
            }
            Self::DEL_ACCOUNT => "DELETE FROM account WHERE id = ?",
            Self::SEL_AUTOBROADCAST => {
                "SELECT id, weight, text FROM autobroadcast WHERE realmid = ? OR realmid = -1"
            }
            Self::SEL_LAST_ATTEMPT_IP => "SELECT last_attempt_ip FROM account WHERE id = ?",
            Self::SEL_LAST_IP => "SELECT last_ip FROM account WHERE id = ?",
            Self::GET_EMAIL_BY_ID => "SELECT email FROM account WHERE id = ?",
            Self::INS_ALDL_IP_LOGGING => {
                "INSERT INTO logs_ip_actions (account_id, character_guid, realm_id, type, ip, systemnote, unixtime, time) VALUES (?, ?, ?, ?, (SELECT last_ip FROM account WHERE id = ?), ?, unix_timestamp(NOW()), NOW())"
            }
            Self::INS_FACL_IP_LOGGING => {
                "INSERT INTO logs_ip_actions (account_id, character_guid, realm_id, type, ip, systemnote, unixtime, time) VALUES (?, ?, ?, ?, (SELECT last_attempt_ip FROM account WHERE id = ?), ?, unix_timestamp(NOW()), NOW())"
            }
            Self::INS_CHAR_IP_LOGGING => {
                "INSERT INTO logs_ip_actions (account_id, character_guid, realm_id, type, ip, systemnote, unixtime, time) VALUES (?, ?, ?, ?, ?, ?, unix_timestamp(NOW()), NOW())"
            }
            Self::INS_FALP_IP_LOGGING => {
                "INSERT INTO logs_ip_actions (account_id, character_guid, realm_id, type, ip, systemnote, unixtime, time) VALUES (?, 0, 0, 1, ?, ?, unix_timestamp(NOW()), NOW())"
            }
            Self::SEL_ACCOUNT_ACCESS_BY_ID => {
                "SELECT SecurityLevel, RealmID FROM account_access WHERE AccountID = ? and (RealmID = ? OR RealmID = -1) ORDER BY SecurityLevel desc"
            }
            Self::SEL_CANNOT_EARN_ACHIEVEMENTS => {
                // RBACData::LoadFromDBCallback applies the first explicit row for an ID,
                // then adds defaults. CalculateNewPermissions expands both sets and subtracts denies.
                "WITH RECURSIVE ancestors(id) AS (
                     SELECT id FROM rbac_permissions WHERE id = 8
                     UNION DISTINCT
                     SELECT link.id FROM rbac_linked_permissions link JOIN ancestors a ON a.id = link.linkedId
                 ), explicit_perms AS (
                     SELECT permissionId, granted, ROW_NUMBER() OVER (PARTITION BY permissionId ORDER BY realmId) AS precedence
                     FROM rbac_account_permissions WHERE accountId = ? AND realmId IN (-1, ?)
                 ), roots AS (
                     SELECT e.permissionId, e.granted FROM explicit_perms e WHERE precedence = 1
                     UNION ALL SELECT permissionId, 1 FROM rbac_default_permissions WHERE secId = ? AND realmId IN (-1, ?)
                 )
                 SELECT CAST(COALESCE(MAX(roots.granted), 0) = 1 AND COALESCE(MIN(roots.granted), 1) = 1 AS UNSIGNED)
                 FROM roots JOIN ancestors ON roots.permissionId = ancestors.id"
            }
            Self::SEL_RBAC_PERMISSIONS => {
                "SELECT id, name FROM rbac_permissions"
            }
            Self::SEL_RBAC_LINKED_PERMISSIONS => {
                "SELECT id, linkedId FROM rbac_linked_permissions"
            }
            Self::SEL_RBAC_DEFAULT_PERMISSIONS => {
                "SELECT secId, permissionId FROM rbac_default_permissions WHERE realmId = ? OR realmId = -1"
            }
            Self::SEL_RBAC_ACCOUNT_PERMISSIONS => {
                "SELECT permissionId, granted FROM rbac_account_permissions WHERE accountId = ? AND (realmId = ? OR realmId = -1) ORDER BY permissionId, realmId"
            }
            Self::INS_RBAC_ACCOUNT_PERMISSION => {
                "INSERT INTO rbac_account_permissions (accountId, permissionId, granted, realmId) VALUES (?, ?, ?, ?) ON DUPLICATE KEY UPDATE granted = VALUES(granted)"
            }
            Self::DEL_RBAC_ACCOUNT_PERMISSION => {
                "DELETE FROM rbac_account_permissions WHERE accountId = ? AND permissionId = ? AND (realmId = ? OR realmId = -1)"
            }
            Self::INS_ACCOUNT_MUTE => {
                "INSERT INTO account_muted VALUES (?, UNIX_TIMESTAMP(), ?, ?, ?)"
            }
            Self::SEL_ACCOUNT_MUTE_INFO => {
                "SELECT mutedate, mutetime, mutereason, mutedby FROM account_muted WHERE guid = ? ORDER BY mutedate ASC"
            }
            Self::DEL_ACCOUNT_MUTED => "DELETE FROM account_muted WHERE guid = ?",
            Self::SEL_SECRET_DIGEST => "SELECT digest FROM secret_digest WHERE id = ?",
            Self::INS_SECRET_DIGEST => "INSERT INTO secret_digest (id, digest) VALUES (?,?)",
            Self::DEL_SECRET_DIGEST => "DELETE FROM secret_digest WHERE id = ?",
            Self::SEL_ACCOUNT_TOTP_SECRET => "SELECT totp_secret FROM account WHERE id = ?",
            Self::UPD_ACCOUNT_TOTP_SECRET => "UPDATE account SET totp_secret = ? WHERE id = ?",
            Self::SEL_BNET_AUTHENTICATION => {
                "SELECT ba.id, ba.srp_version, COALESCE(ba.salt, 0x0000000000000000000000000000000000000000000000000000000000000000), ba.verifier, ba.failed_logins, ba.LoginTicket, ba.LoginTicketExpiry, bab.unbandate > UNIX_TIMESTAMP() OR bab.unbandate = bab.bandate FROM battlenet_accounts ba LEFT JOIN battlenet_account_bans bab ON ba.id = bab.id WHERE email = ?"
            }
            Self::UPD_BNET_AUTHENTICATION => {
                "UPDATE battlenet_accounts SET LoginTicket = ?, LoginTicketExpiry = ? WHERE id = ?"
            }
            Self::SEL_BNET_EXISTING_AUTHENTICATION => {
                "SELECT LoginTicketExpiry FROM battlenet_accounts WHERE LoginTicket = ?"
            }
            Self::SEL_BNET_EXISTING_AUTHENTICATION_BY_ID => {
                "SELECT LoginTicket FROM battlenet_accounts WHERE id = ?"
            }
            Self::UPD_BNET_EXISTING_AUTHENTICATION => {
                "UPDATE battlenet_accounts SET LoginTicketExpiry = ? WHERE LoginTicket = ?"
            }
            Self::SEL_BNET_ACCOUNT_INFO => concat!(
                "SELECT ba.id, UPPER(ba.email), ba.locked, ba.lock_country, ba.last_ip, ",
                "ba.LoginTicketExpiry, bab.unbandate > UNIX_TIMESTAMP() OR bab.unbandate = bab.bandate, ",
                "bab.unbandate = bab.bandate, a.id, a.username, ab.unbandate, ",
                "ab.unbandate = ab.bandate, aa.SecurityLevel ",
                "FROM battlenet_accounts ba LEFT JOIN battlenet_account_bans bab ON ba.id = bab.id ",
                "LEFT JOIN account a ON ba.id = a.battlenet_account ",
                "LEFT JOIN account_banned ab ON a.id = ab.id AND ab.active = 1 ",
                "LEFT JOIN account_access aa ON a.id = aa.AccountID AND aa.RealmID = -1 ",
                "WHERE ba.LoginTicket = ? ORDER BY a.id",
            ),
            Self::UPD_BNET_LAST_LOGIN_INFO => {
                "UPDATE battlenet_accounts SET last_ip = ?, last_login = NOW(), locale = ?, failed_logins = 0, os = ? WHERE id = ?"
            }
            Self::UPD_BNET_GAME_ACCOUNT_LOGIN_INFO => {
                "UPDATE account SET session_key_bnet = ?, last_ip = ?, last_login = NOW(), locale = ?, failed_logins = 0, os = ?, timezone_offset = ? WHERE username = ?"
            }
            Self::SEL_BNET_CHARACTER_COUNTS_BY_ACCOUNT_ID => {
                "SELECT rc.acctid, rc.numchars, r.id, r.Region, r.Battlegroup FROM realmcharacters rc INNER JOIN realmlist r ON rc.realmid = r.id WHERE rc.acctid = ?"
            }
            Self::SEL_BNET_CHARACTER_COUNTS_BY_BNET_ID => {
                "SELECT rc.acctid, rc.numchars, r.id, r.Region, r.Battlegroup FROM realmcharacters rc INNER JOIN realmlist r ON rc.realmid = r.id LEFT JOIN account a ON rc.acctid = a.id WHERE a.battlenet_account = ?"
            }
            Self::SEL_BNET_LAST_PLAYER_CHARACTERS => {
                "SELECT lpc.accountId, lpc.region, lpc.battlegroup, lpc.realmId, lpc.characterName, lpc.characterGUID, lpc.lastPlayedTime FROM account_last_played_character lpc LEFT JOIN account a ON lpc.accountId = a.id WHERE a.battlenet_account = ?"
            }
            Self::DEL_BNET_LAST_PLAYER_CHARACTERS => {
                "DELETE FROM account_last_played_character WHERE accountId = ? AND region = ? AND battlegroup = ?"
            }
            Self::INS_BNET_LAST_PLAYER_CHARACTERS => {
                "INSERT INTO account_last_played_character (accountId, region, battlegroup, realmId, characterName, characterGUID, lastPlayedTime) VALUES (?,?,?,?,?,?,?)"
            }
            Self::INS_BNET_ACCOUNT => {
                "INSERT INTO battlenet_accounts (`email`,`srp_version`,`salt`,`verifier`) VALUES (?, ?, ?, ?)"
            }
            Self::SEL_BNET_ACCOUNT_EMAIL_BY_ID => {
                "SELECT email FROM battlenet_accounts WHERE id = ?"
            }
            Self::SEL_BNET_ACCOUNT_ID_BY_EMAIL => {
                "SELECT id FROM battlenet_accounts WHERE email = ?"
            }
            Self::UPD_BNET_LOGON => {
                "UPDATE battlenet_accounts SET srp_version = ?, salt = ?, verifier = ? WHERE id = ?"
            }
            Self::SEL_BNET_CHECK_PASSWORD => {
                "SELECT srp_version, COALESCE(salt, 0x0000000000000000000000000000000000000000000000000000000000000000), verifier FROM battlenet_accounts WHERE id = ?"
            }
            Self::SEL_BNET_CHECK_PASSWORD_BY_EMAIL => {
                "SELECT id, srp_version, COALESCE(salt, 0x0000000000000000000000000000000000000000000000000000000000000000), verifier FROM battlenet_accounts WHERE email = ?"
            }
            Self::UPD_BNET_ACCOUNT_LOCK => "UPDATE battlenet_accounts SET locked = ? WHERE id = ?",
            Self::UPD_BNET_ACCOUNT_LOCK_CONTRY => {
                "UPDATE battlenet_accounts SET lock_country = ? WHERE id = ?"
            }
            Self::SEL_BNET_ACCOUNT_ID_BY_GAME_ACCOUNT => {
                "SELECT battlenet_account FROM account WHERE id = ?"
            }
            Self::SEL_BNET_GAME_ACCOUNT_IDS => "SELECT id, battlenet_account FROM account",
            Self::UPD_BNET_GAME_ACCOUNT_LINK => {
                "UPDATE account SET battlenet_account = ?, battlenet_index = ? WHERE id = ?"
            }
            Self::SEL_BNET_MAX_ACCOUNT_INDEX => {
                "SELECT MAX(battlenet_index) FROM account WHERE battlenet_account = ?"
            }
            Self::SEL_BNET_GAME_ACCOUNT_LIST_SMALL => {
                "SELECT a.id, a.username FROM account a LEFT JOIN battlenet_accounts ba ON a.battlenet_account = ba.id WHERE ba.email = ?"
            }
            Self::SEL_BNET_GAME_ACCOUNT_LIST => {
                "SELECT a.username, a.expansion, ab.bandate, ab.unbandate, ab.banreason FROM account AS a LEFT JOIN account_banned AS ab ON a.id = ab.id AND ab.active = 1 INNER JOIN battlenet_accounts AS ba ON a.battlenet_account = ba.id WHERE ba.LoginTicket = ? ORDER BY a.id"
            }
            Self::UPD_BNET_FAILED_LOGINS => {
                "UPDATE battlenet_accounts SET failed_logins = failed_logins + 1 WHERE id = ?"
            }
            Self::INS_BNET_ACCOUNT_AUTO_BANNED => {
                "INSERT INTO battlenet_account_bans(id, bandate, unbandate, bannedby, banreason) VALUES(?, UNIX_TIMESTAMP(), UNIX_TIMESTAMP()+?, 'Trinity Auth', 'Failed login autoban')"
            }
            Self::DEL_BNET_EXPIRED_ACCOUNT_BANNED => {
                "DELETE FROM battlenet_account_bans WHERE unbandate<>bandate AND unbandate<=UNIX_TIMESTAMP()"
            }
            Self::UPD_BNET_RESET_FAILED_LOGINS => {
                "UPDATE battlenet_accounts SET failed_logins = 0 WHERE id = ?"
            }
            Self::SEL_LAST_CHAR_UNDELETE => {
                "SELECT LastCharacterUndelete FROM battlenet_accounts WHERE Id = ?"
            }
            Self::UPD_LAST_CHAR_UNDELETE => {
                "UPDATE battlenet_accounts SET LastCharacterUndelete = UNIX_TIMESTAMP() WHERE Id = ?"
            }
            Self::SEL_ACCOUNT_TOYS => {
                "SELECT itemId, isFavourite, hasFanfare FROM battlenet_account_toys WHERE accountId = ?"
            }
            Self::REP_ACCOUNT_TOYS => {
                "REPLACE INTO battlenet_account_toys (accountId, itemId, isFavourite, hasFanfare) VALUES (?, ?, ?, ?)"
            }
            Self::SEL_BATTLE_PETS => concat!(
                "SELECT bp.guid, bp.species, bp.breed, bp.displayId, bp.level, bp.exp, bp.health, bp.quality, bp.flags, bp.name, bp.nameTimestamp, bp.owner, ",
                "dn.genitive, dn.dative, dn.accusative, dn.instrumental, dn.prepositional ",
                "FROM battle_pets bp LEFT JOIN battle_pet_declinedname dn ON bp.guid = dn.guid ",
                "WHERE bp.battlenetAccountId = ? AND (bp.ownerRealmId IS NULL OR bp.ownerRealmId = ?)",
            ),
            Self::INS_BATTLE_PETS => {
                "INSERT INTO battle_pets (guid, battlenetAccountId, species, breed, displayId, level, exp, health, quality, flags, name, nameTimestamp, owner, ownerRealmId) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)"
            }
            Self::DEL_BATTLE_PETS => {
                "DELETE FROM battle_pets WHERE battlenetAccountId = ? AND guid = ?"
            }
            Self::DEL_BATTLE_PETS_BY_OWNER => {
                "DELETE FROM battle_pets WHERE owner = ? AND ownerRealmId = ?"
            }
            Self::UPD_BATTLE_PETS => {
                "UPDATE battle_pets SET level = ?, exp = ?, health = ?, quality = ?, flags = ?, name = ?, nameTimestamp = ? WHERE battlenetAccountId = ? AND guid = ?"
            }
            Self::SEL_BATTLE_PET_SLOTS => {
                "SELECT id, battlePetGuid, locked FROM battle_pet_slots WHERE battlenetAccountId = ?"
            }
            Self::INS_BATTLE_PET_SLOTS => {
                "INSERT INTO battle_pet_slots (id, battlenetAccountId, battlePetGuid, locked) VALUES (?, ?, ?, ?)"
            }
            Self::DEL_BATTLE_PET_SLOTS => {
                "DELETE FROM battle_pet_slots WHERE battlenetAccountId = ?"
            }
            Self::INS_BATTLE_PET_DECLINED_NAME => {
                "INSERT INTO battle_pet_declinedname (guid, genitive, dative, accusative, instrumental, prepositional) VALUES (?, ?, ?, ?, ?, ?)"
            }
            Self::DEL_BATTLE_PET_DECLINED_NAME => {
                "DELETE FROM battle_pet_declinedname WHERE guid = ?"
            }
            Self::DEL_BATTLE_PET_DECLINED_NAME_BY_OWNER => {
                "DELETE dn FROM battle_pet_declinedname dn INNER JOIN battle_pets bp ON dn.guid = bp.guid WHERE bp.owner = ? AND bp.ownerRealmId = ?"
            }
            Self::SEL_BATTLE_PET_ADD_REQUEST => concat!(
                "SELECT req.battlenetAccountId, req.battlePetGuid, req.species, req.breed, req.displayId, req.level, req.exp, req.health, req.quality, req.flags, req.name, req.nameTimestamp, req.owner, pet.guid IS NOT NULL ",
                "FROM battle_pet_add_requests req LEFT JOIN battle_pets pet ON pet.guid = req.battlePetGuid ",
                "WHERE req.requestKey = ?",
            ),
            Self::INS_BATTLE_PET_ADD_REQUEST => {
                "INSERT INTO battle_pet_add_requests (battlenetAccountId, requestKey, battlePetGuid, species, breed, displayId, level, exp, health, quality, flags, name, nameTimestamp, owner) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)"
            }
            Self::LOCK_BATTLE_PET_ACCOUNT_FENCE => {
                "UPDATE battle_pet_account_fences SET operationSerial = operationSerial + 1 WHERE battlenetAccountId = ? AND generation = ?"
            }
            Self::SEL_ACCOUNT_HEIRLOOMS => {
                "SELECT itemId, flags FROM battlenet_account_heirlooms WHERE accountId = ?"
            }
            Self::REP_ACCOUNT_HEIRLOOMS => {
                "REPLACE INTO battlenet_account_heirlooms (accountId, itemId, flags) VALUES (?, ?, ?)"
            }
            Self::SEL_ACCOUNT_MOUNTS => {
                "SELECT mountSpellId, flags FROM battlenet_account_mounts WHERE battlenetAccountId = ?"
            }
            Self::REP_ACCOUNT_MOUNTS => {
                "REPLACE INTO battlenet_account_mounts (battlenetAccountId, mountSpellId, flags) VALUES (?, ?, ?)"
            }
            Self::SEL_BNET_ITEM_APPEARANCES => {
                "SELECT blobIndex, appearanceMask FROM battlenet_item_appearances WHERE battlenetAccountId = ? ORDER BY blobIndex DESC"
            }
            Self::INS_BNET_ITEM_APPEARANCES => {
                "INSERT INTO battlenet_item_appearances (battlenetAccountId, blobIndex, appearanceMask) VALUES (?, ?, ?) ON DUPLICATE KEY UPDATE appearanceMask = appearanceMask | VALUES(appearanceMask)"
            }
            Self::SEL_BNET_ITEM_FAVORITE_APPEARANCES => {
                "SELECT itemModifiedAppearanceId FROM battlenet_item_favorite_appearances WHERE battlenetAccountId = ?"
            }
            Self::INS_BNET_ITEM_FAVORITE_APPEARANCE => {
                "INSERT INTO battlenet_item_favorite_appearances (battlenetAccountId, itemModifiedAppearanceId) VALUES (?, ?)"
            }
            Self::DEL_BNET_ITEM_FAVORITE_APPEARANCE => {
                "DELETE FROM battlenet_item_favorite_appearances WHERE battlenetAccountId = ? AND itemModifiedAppearanceId = ?"
            }
            Self::SEL_BNET_TRANSMOG_ILLUSIONS => {
                "SELECT blobIndex, illusionMask FROM battlenet_account_transmog_illusions WHERE battlenetAccountId = ? ORDER BY blobIndex DESC"
            }
            Self::INS_BNET_TRANSMOG_ILLUSIONS => {
                "INSERT INTO battlenet_account_transmog_illusions (battlenetAccountId, blobIndex, illusionMask) VALUES (?, ?, ?) ON DUPLICATE KEY UPDATE illusionMask = illusionMask | VALUES(illusionMask)"
            }
        }
    }
}
