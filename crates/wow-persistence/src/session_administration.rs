//! Authenticated-session admission-ban and support-report persistence capabilities.
//! Mechanical relocation from lib.rs in #578; public crate-root paths are retained.

use crate::{LogicalDatabaseLikeCpp, PersistenceFutureLikeCpp, PersistenceOutcomeLikeCpp};

/// The two persistence targets supported by C++ `World::BanAccount` for the
/// packet-spoof admission path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PacketSpoofBanTargetLikeCpp {
    Account { account_id: u32 },
    Ip { address: String },
}

/// One semantic PacketSpoof ban write. Statement selection and transaction
/// construction remain private to the concrete adapter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PacketSpoofBanWriteRequestLikeCpp {
    pub target: PacketSpoofBanTargetLikeCpp,
    pub duration_secs: u32,
    pub author: String,
    pub reason: String,
}

impl PacketSpoofBanWriteRequestLikeCpp {
    pub fn logical_database(&self) -> LogicalDatabaseLikeCpp {
        LogicalDatabaseLikeCpp::Login
    }
}

/// The IP lookup is deliberately classified separately from the subsequent
/// ban write: current Rust behavior still attempts the ban when this lookup
/// fails, but has no affected sessions to kick afterward.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PacketSpoofAffectedAccountsLoadOutcomeLikeCpp {
    Loaded(Vec<u32>),
    Failed { reason: String },
}

/// SQLx-free admission persistence capability for PacketSpoof bans.
pub trait PacketSpoofBanPersistencePortLikeCpp: Send + Sync {
    fn load_accounts_by_ip_like_cpp<'a>(
        &'a self,
        address: &'a str,
    ) -> PersistenceFutureLikeCpp<'a, PacketSpoofAffectedAccountsLoadOutcomeLikeCpp>;

    fn persist_packet_spoof_ban_like_cpp<'a>(
        &'a self,
        request: PacketSpoofBanWriteRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp>;
}

/// One legacy `CMSG_BUG_REPORT` write. The packet's report-type bit is parsed
/// by gameplay but C++ persists only Text and DiagInfo in that order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SupportBugReportWriteRequestLikeCpp {
    pub text: String,
    pub diagnostic_info: String,
}

impl SupportBugReportWriteRequestLikeCpp {
    pub fn logical_database(&self) -> LogicalDatabaseLikeCpp {
        LogicalDatabaseLikeCpp::Characters
    }
}

/// Ticket category matching C++ `SupportMgr` (`BugTicket`, `ComplaintTicket`,
/// `SuggestionTicket`, `SupportMgr.h`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SupportTicketKindLikeCpp {
    Bug,
    Complaint,
    Suggestion,
}

impl SupportTicketKindLikeCpp {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Bug => "bug",
            Self::Complaint => "complaint",
            Self::Suggestion => "suggestion",
        }
    }
}

/// One persisted chat line row in `characters.gm_complaint_chatlog`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SupportTicketChatLineRowLikeCpp {
    pub timestamp: i64,
    pub text: String,
}

/// Persisted row for `characters.gm_bug` or `characters.gm_suggestion`.
#[derive(Debug, Clone, PartialEq)]
pub struct SupportBugOrSuggestionRowLikeCpp {
    pub id: u32,
    pub player_guid_low: u64,
    pub note: String,
    pub create_time: i64,
    pub map_id: u16,
    pub pos_x: f32,
    pub pos_y: f32,
    pub pos_z: f32,
    pub facing: f32,
    pub closed_by: i64,
    pub assigned_to: u64,
    pub comment: String,
}

/// Persisted row for `characters.gm_complaint` plus ordered `gm_complaint_chatlog` rows.
#[derive(Debug, Clone, PartialEq)]
pub struct SupportComplaintRowLikeCpp {
    pub id: u32,
    pub player_guid_low: u64,
    pub note: String,
    pub create_time: i64,
    pub map_id: u16,
    pub pos_x: f32,
    pub pos_y: f32,
    pub pos_z: f32,
    pub facing: f32,
    pub target_character_guid_low: u64,
    pub report_type: i32,
    pub major_category: i32,
    pub minor_category_flags: i32,
    pub report_line_index: Option<i32>,
    pub assigned_to: u64,
    pub closed_by: i64,
    pub comment: String,
    pub chat_lines: Vec<SupportTicketChatLineRowLikeCpp>,
}

/// Startup snapshot loaded from `gm_bug`, `gm_complaint`, `gm_complaint_chatlog`,
/// and `gm_suggestion` (`SupportMgr::Load{Bug,Complaint,Suggestion}Tickets`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LoadedSupportTicketsSnapshotLikeCpp {
    pub bugs: Vec<SupportBugOrSuggestionRowLikeCpp>,
    pub complaints: Vec<SupportComplaintRowLikeCpp>,
    pub suggestions: Vec<SupportBugOrSuggestionRowLikeCpp>,
}

/// SQLx-free persistence capability for legacy `CMSG_BUG_REPORT` and live
/// `SupportMgr` bug/complaint/suggestion tickets (`SupportMgr.cpp`).
pub trait SupportBugReportPersistencePortLikeCpp: Send + Sync {
    fn persist_bug_report_like_cpp<'a>(
        &'a self,
        request: SupportBugReportWriteRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp>;

    fn load_all_support_tickets_like_cpp<'a>(
        &'a self,
    ) -> PersistenceFutureLikeCpp<'a, Result<LoadedSupportTicketsSnapshotLikeCpp, String>> {
        Box::pin(async { Ok(LoadedSupportTicketsSnapshotLikeCpp::default()) })
    }

    fn save_bug_ticket_like_cpp<'a>(
        &'a self,
        _row: SupportBugOrSuggestionRowLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 1 } })
    }

    fn delete_bug_ticket_like_cpp<'a>(
        &'a self,
        _id: u32,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 1 } })
    }

    fn delete_all_bug_tickets_like_cpp<'a>(
        &'a self,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 0 } })
    }

    fn save_complaint_ticket_like_cpp<'a>(
        &'a self,
        _row: SupportComplaintRowLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 1 } })
    }

    fn delete_complaint_ticket_like_cpp<'a>(
        &'a self,
        _id: u32,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 1 } })
    }

    fn delete_all_complaint_tickets_like_cpp<'a>(
        &'a self,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 0 } })
    }

    fn save_suggestion_ticket_like_cpp<'a>(
        &'a self,
        _row: SupportBugOrSuggestionRowLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 1 } })
    }

    fn delete_suggestion_ticket_like_cpp<'a>(
        &'a self,
        _id: u32,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 1 } })
    }

    fn delete_all_suggestion_tickets_like_cpp<'a>(
        &'a self,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 0 } })
    }
}
