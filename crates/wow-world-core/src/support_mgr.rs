// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Canonical live `SupportMgr` ticket runtime (`SupportMgr.h`, `SupportMgr.cpp`,
//! Wave P2.216 / `#48`).
//!
//! Single process-wide authority behind a leaf-scoped `Mutex` (NEVER held across
//! `.await`, I/O, or packet delivery). All DB writes are prepared under the lock,
//! persisted strictly outside the lock, and committed into live memory only after
//! persistence reports `Applied` (or when no persistence port is configured).

use std::collections::BTreeMap;
use std::sync::{Mutex, OnceLock};

use wow_core::{ObjectGuid, Position};
use wow_persistence::{
    LoadedSupportTicketsSnapshotLikeCpp, SupportBugOrSuggestionRowLikeCpp,
    SupportComplaintRowLikeCpp, SupportTicketChatLineRowLikeCpp, SupportTicketKindLikeCpp,
};

/// Canonical in-memory `BugTicket` or `SuggestionTicket` (`SupportMgr.h`).
#[derive(Debug, Clone, PartialEq)]
pub struct SupportTextTicketLikeCpp {
    pub id: u32,
    pub player_guid: ObjectGuid,
    pub player_name: String,
    pub note: String,
    pub create_time: i64,
    pub map_id: u16,
    pub position: Position,
    pub closed_by: i64,
    pub assigned_to: ObjectGuid,
    pub assigned_to_name: String,
    pub assigned_to_security: u8,
    pub comment: String,
}

impl SupportTextTicketLikeCpp {
    pub const fn is_closed(&self) -> bool {
        self.closed_by != 0
    }

    pub fn is_assigned(&self) -> bool {
        !self.assigned_to.is_empty()
    }

    pub fn is_assigned_to(&self, guid: ObjectGuid) -> bool {
        !guid.is_empty() && self.assigned_to == guid
    }

    pub fn is_assigned_not_to(&self, guid: ObjectGuid) -> bool {
        self.is_assigned() && self.assigned_to != guid
    }

    pub fn to_persist_row(&self) -> SupportBugOrSuggestionRowLikeCpp {
        SupportBugOrSuggestionRowLikeCpp {
            id: self.id,
            player_guid_low: self.player_guid.counter().max(0) as u64,
            note: self.note.clone(),
            create_time: self.create_time,
            map_id: self.map_id,
            pos_x: self.position.x,
            pos_y: self.position.y,
            pos_z: self.position.z,
            facing: self.position.orientation,
            closed_by: self.closed_by,
            assigned_to: self.assigned_to.counter().max(0) as u64,
            comment: self.comment.clone(),
        }
    }

    pub fn from_persist_row(row: SupportBugOrSuggestionRowLikeCpp, realm_id: u16) -> Self {
        let player_guid = if row.player_guid_low == 0 {
            ObjectGuid::EMPTY
        } else {
            ObjectGuid::create_player(realm_id, row.player_guid_low as i64)
        };
        let assigned_to = if row.assigned_to == 0 {
            ObjectGuid::EMPTY
        } else {
            ObjectGuid::create_player(realm_id, row.assigned_to as i64)
        };
        Self {
            id: row.id,
            player_guid,
            player_name: String::new(),
            note: row.note,
            create_time: row.create_time,
            map_id: row.map_id,
            position: Position::new(row.pos_x, row.pos_y, row.pos_z, row.facing),
            closed_by: row.closed_by,
            assigned_to,
            assigned_to_name: String::new(),
            assigned_to_security: 0,
            comment: row.comment,
        }
    }
}

/// Canonical in-memory `ComplaintTicket` (`SupportMgr.h`).
#[derive(Debug, Clone, PartialEq)]
pub struct SupportComplaintTicketLikeCpp {
    pub base: SupportTextTicketLikeCpp,
    pub target_character_guid: ObjectGuid,
    pub report_type: i32,
    pub major_category: i32,
    pub minor_category_flags: i32,
    pub report_line_index: Option<i32>,
    pub chat_lines: Vec<SupportTicketChatLineRowLikeCpp>,
}

impl SupportComplaintTicketLikeCpp {
    pub fn to_persist_row(&self) -> SupportComplaintRowLikeCpp {
        SupportComplaintRowLikeCpp {
            id: self.base.id,
            player_guid_low: self.base.player_guid.counter().max(0) as u64,
            note: self.base.note.clone(),
            create_time: self.base.create_time,
            map_id: self.base.map_id,
            pos_x: self.base.position.x,
            pos_y: self.base.position.y,
            pos_z: self.base.position.z,
            facing: self.base.position.orientation,
            target_character_guid_low: self.target_character_guid.counter().max(0) as u64,
            report_type: self.report_type,
            major_category: self.major_category,
            minor_category_flags: self.minor_category_flags,
            report_line_index: self.report_line_index,
            assigned_to: self.base.assigned_to.counter().max(0) as u64,
            closed_by: self.base.closed_by,
            comment: self.base.comment.clone(),
            chat_lines: self.chat_lines.clone(),
        }
    }

    pub fn from_persist_row(row: SupportComplaintRowLikeCpp, realm_id: u16) -> Self {
        let base = SupportTextTicketLikeCpp::from_persist_row(
            SupportBugOrSuggestionRowLikeCpp {
                id: row.id,
                player_guid_low: row.player_guid_low,
                note: row.note,
                create_time: row.create_time,
                map_id: row.map_id,
                pos_x: row.pos_x,
                pos_y: row.pos_y,
                pos_z: row.pos_z,
                facing: row.facing,
                closed_by: row.closed_by,
                assigned_to: row.assigned_to,
                comment: row.comment,
            },
            realm_id,
        );
        let target_character_guid = if row.target_character_guid_low == 0 {
            ObjectGuid::EMPTY
        } else {
            ObjectGuid::create_player(realm_id, row.target_character_guid_low as i64)
        };
        Self {
            base,
            target_character_guid,
            report_type: row.report_type,
            major_category: row.major_category,
            minor_category_flags: row.minor_category_flags,
            report_line_index: row.report_line_index,
            chat_lines: row.chat_lines,
        }
    }
}

/// Prepared mutation payload ready to persist outside the `SupportMgr` lock.
#[derive(Debug, Clone, PartialEq)]
pub enum PreparedSupportTicketSaveLikeCpp {
    Bug(SupportTextTicketLikeCpp),
    Complaint(SupportComplaintTicketLikeCpp),
    Suggestion(SupportTextTicketLikeCpp),
}

impl PreparedSupportTicketSaveLikeCpp {
    pub const fn base(&self) -> &SupportTextTicketLikeCpp {
        match self {
            Self::Bug(t) | Self::Suggestion(t) => t,
            Self::Complaint(c) => &c.base,
        }
    }
}

#[derive(Debug, Default)]
struct SupportMgrInner {
    support_system_override: Option<bool>,
    tickets_config_enabled: Option<bool>,
    bugs: BTreeMap<u32, SupportTextTicketLikeCpp>,
    complaints: BTreeMap<u32, SupportComplaintTicketLikeCpp>,
    suggestions: BTreeMap<u32, SupportTextTicketLikeCpp>,
    last_bug_id: u32,
    last_complaint_id: u32,
    last_suggestion_id: u32,
    last_change: i64,
}

/// Canonical process-wide `SupportMgr` (`SupportMgr::instance()`).
#[derive(Debug, Default)]
pub struct SupportMgrLikeCpp {
    inner: Mutex<SupportMgrInner>,
}

/// Global live `SupportMgr` singleton (`sSupportMgr`).
pub fn global_support_mgr_like_cpp() -> &'static SupportMgrLikeCpp {
    static INSTANCE: OnceLock<SupportMgrLikeCpp> = OnceLock::new();
    INSTANCE.get_or_init(SupportMgrLikeCpp::new)
}

impl SupportMgrLikeCpp {
    pub fn new() -> Self {
        Self::default()
    }

    /// Clear all tickets, IDs, and runtime toggles (intended for isolated tests).
    pub fn clear_all_for_test_like_cpp(&self) {
        if let Ok(mut g) = self.inner.lock() {
            *g = SupportMgrInner::default();
        }
    }

    pub fn set_tickets_config_enabled_like_cpp(&self, enabled: bool) {
        if let Ok(mut g) = self.inner.lock() {
            g.tickets_config_enabled = Some(enabled);
        }
    }

    pub fn tickets_config_enabled_like_cpp(&self) -> bool {
        self.inner
            .lock()
            .ok()
            .and_then(|g| g.tickets_config_enabled)
            .unwrap_or(true)
    }

    pub fn effective_support_system_status_like_cpp(&self, policy_enabled: bool) -> bool {
        self.inner
            .lock()
            .ok()
            .and_then(|g| g.support_system_override)
            .unwrap_or(policy_enabled)
    }

    pub fn toggle_support_system_status_like_cpp(&self, policy_default: bool) -> bool {
        let Ok(mut g) = self.inner.lock() else {
            return policy_default;
        };
        let next = !g.support_system_override.unwrap_or(policy_default);
        g.support_system_override = Some(next);
        next
    }

    /// Hydrate all tickets from startup DB snapshot (`SupportMgr::Load*Tickets`).
    pub fn hydrate_from_snapshot_like_cpp(
        &self,
        snapshot: LoadedSupportTicketsSnapshotLikeCpp,
        realm_id: u16,
    ) -> (usize, usize, usize) {
        let Ok(mut g) = self.inner.lock() else {
            return (0, 0, 0);
        };
        g.bugs.clear();
        g.complaints.clear();
        g.suggestions.clear();
        g.last_bug_id = 0;
        g.last_complaint_id = 0;
        g.last_suggestion_id = 0;

        for row in snapshot.bugs {
            g.last_bug_id = g.last_bug_id.max(row.id);
            g.bugs.insert(
                row.id,
                SupportTextTicketLikeCpp::from_persist_row(row, realm_id),
            );
        }
        for row in snapshot.complaints {
            g.last_complaint_id = g.last_complaint_id.max(row.id);
            g.complaints.insert(
                row.id,
                SupportComplaintTicketLikeCpp::from_persist_row(row, realm_id),
            );
        }
        for row in snapshot.suggestions {
            g.last_suggestion_id = g.last_suggestion_id.max(row.id);
            g.suggestions.insert(
                row.id,
                SupportTextTicketLikeCpp::from_persist_row(row, realm_id),
            );
        }
        (g.bugs.len(), g.complaints.len(), g.suggestions.len())
    }

    pub fn generate_next_id_like_cpp(&self, kind: SupportTicketKindLikeCpp) -> u32 {
        let Ok(mut g) = self.inner.lock() else {
            return 1;
        };
        match kind {
            SupportTicketKindLikeCpp::Bug => {
                g.last_bug_id = g.last_bug_id.saturating_add(1);
                g.last_bug_id
            }
            SupportTicketKindLikeCpp::Complaint => {
                g.last_complaint_id = g.last_complaint_id.saturating_add(1);
                g.last_complaint_id
            }
            SupportTicketKindLikeCpp::Suggestion => {
                g.last_suggestion_id = g.last_suggestion_id.saturating_add(1);
                g.last_suggestion_id
            }
        }
    }

    /// Commit a newly created or updated ticket into live memory (after DB `Applied`).
    pub fn commit_saved_ticket_like_cpp(
        &self,
        saved: PreparedSupportTicketSaveLikeCpp,
        now_unix: i64,
    ) {
        let Ok(mut g) = self.inner.lock() else {
            return;
        };
        g.last_change = now_unix;
        match saved {
            PreparedSupportTicketSaveLikeCpp::Bug(t) => {
                g.last_bug_id = g.last_bug_id.max(t.id);
                g.bugs.insert(t.id, t);
            }
            PreparedSupportTicketSaveLikeCpp::Complaint(c) => {
                g.last_complaint_id = g.last_complaint_id.max(c.base.id);
                g.complaints.insert(c.base.id, c);
            }
            PreparedSupportTicketSaveLikeCpp::Suggestion(t) => {
                g.last_suggestion_id = g.last_suggestion_id.max(t.id);
                g.suggestions.insert(t.id, t);
            }
        }
    }

    pub fn open_ticket_count_like_cpp(&self, kind: SupportTicketKindLikeCpp) -> usize {
        let Ok(g) = self.inner.lock() else {
            return 0;
        };
        match kind {
            SupportTicketKindLikeCpp::Bug => g.bugs.values().filter(|t| !t.is_closed()).count(),
            SupportTicketKindLikeCpp::Complaint => g
                .complaints
                .values()
                .filter(|c| !c.base.is_closed())
                .count(),
            SupportTicketKindLikeCpp::Suggestion => {
                g.suggestions.values().filter(|t| !t.is_closed()).count()
            }
        }
    }

    pub fn total_ticket_count_like_cpp(&self, kind: SupportTicketKindLikeCpp) -> usize {
        let Ok(g) = self.inner.lock() else {
            return 0;
        };
        match kind {
            SupportTicketKindLikeCpp::Bug => g.bugs.len(),
            SupportTicketKindLikeCpp::Complaint => g.complaints.len(),
            SupportTicketKindLikeCpp::Suggestion => g.suggestions.len(),
        }
    }

    pub fn get_ticket_base_like_cpp(
        &self,
        kind: SupportTicketKindLikeCpp,
        id: u32,
    ) -> Option<SupportTextTicketLikeCpp> {
        let g = self.inner.lock().ok()?;
        match kind {
            SupportTicketKindLikeCpp::Bug => g.bugs.get(&id).cloned(),
            SupportTicketKindLikeCpp::Complaint => g.complaints.get(&id).map(|c| c.base.clone()),
            SupportTicketKindLikeCpp::Suggestion => g.suggestions.get(&id).cloned(),
        }
    }

    pub fn get_complaint_like_cpp(&self, id: u32) -> Option<SupportComplaintTicketLikeCpp> {
        self.inner.lock().ok()?.complaints.get(&id).cloned()
    }

    pub fn list_tickets_like_cpp(
        &self,
        kind: SupportTicketKindLikeCpp,
        closed: bool,
    ) -> Vec<SupportTextTicketLikeCpp> {
        let Ok(g) = self.inner.lock() else {
            return Vec::new();
        };
        match kind {
            SupportTicketKindLikeCpp::Bug => g
                .bugs
                .values()
                .filter(|t| t.is_closed() == closed)
                .cloned()
                .collect(),
            SupportTicketKindLikeCpp::Complaint => g
                .complaints
                .values()
                .filter(|c| c.base.is_closed() == closed)
                .map(|c| c.base.clone())
                .collect(),
            SupportTicketKindLikeCpp::Suggestion => g
                .suggestions
                .values()
                .filter(|t| t.is_closed() == closed)
                .cloned()
                .collect(),
        }
    }

    /// Validate and prepare `.ticket <kind> assign <id> <target>` (`cs_ticket.cpp:109-165`).
    pub fn prepare_assign_like_cpp(
        &self,
        kind: SupportTicketKindLikeCpp,
        id: u32,
        actor_guid: ObjectGuid,
        target_guid: ObjectGuid,
        target_name: String,
        target_security: u8,
    ) -> Result<PreparedSupportTicketSaveLikeCpp, String> {
        let g = self
            .inner
            .lock()
            .map_err(|_| "SupportMgr lock poisoned.".to_string())?;
        let mut ticket =
            clone_prepared(&g, kind, id).ok_or_else(|| "Ticket does not exist.".to_string())?;
        let base = prepared_base_mut(&mut ticket);
        if base.is_closed() {
            return Err("Ticket does not exist.".to_string());
        }
        if base.is_assigned_to(target_guid) {
            return Err(format!("Ticket {id} is already assigned to that player."));
        }
        if !actor_guid.is_empty() && base.is_assigned_not_to(actor_guid) {
            return Err(format!("Ticket {id} is already assigned to another GM."));
        }
        base.assigned_to = target_guid;
        base.assigned_to_name = target_name;
        base.assigned_to_security = target_security;
        Ok(ticket)
    }

    /// Validate and prepare `.ticket <kind> unassign <id>` (`cs_ticket.cpp:303-351`).
    pub fn prepare_unassign_like_cpp(
        &self,
        kind: SupportTicketKindLikeCpp,
        id: u32,
        actor_security: u8,
        assigned_security_override: Option<u8>,
    ) -> Result<(PreparedSupportTicketSaveLikeCpp, String), String> {
        let g = self
            .inner
            .lock()
            .map_err(|_| "SupportMgr lock poisoned.".to_string())?;
        let mut ticket =
            clone_prepared(&g, kind, id).ok_or_else(|| "Ticket does not exist.".to_string())?;
        let base = prepared_base_mut(&mut ticket);
        if base.is_closed() {
            return Err("Ticket does not exist.".to_string());
        }
        if !base.is_assigned() {
            return Err(format!("Ticket {id} has not been assigned."));
        }
        let assigned_security = assigned_security_override.unwrap_or(base.assigned_to_security);
        if assigned_security > actor_security {
            return Err(
                "You cannot unassign a ticket assigned to a higher security level GM.".to_string(),
            );
        }
        let prev_name = display_name(&base.assigned_to_name, base.assigned_to);
        base.assigned_to = ObjectGuid::EMPTY;
        base.assigned_to_name.clear();
        base.assigned_to_security = 0;
        Ok((ticket, prev_name))
    }

    /// Validate and prepare `.ticket <kind> comment <id> <comment>` (`cs_ticket.cpp:205-242`).
    pub fn prepare_comment_like_cpp(
        &self,
        kind: SupportTicketKindLikeCpp,
        id: u32,
        actor_guid: ObjectGuid,
        comment: String,
    ) -> Result<PreparedSupportTicketSaveLikeCpp, String> {
        let g = self
            .inner
            .lock()
            .map_err(|_| "SupportMgr lock poisoned.".to_string())?;
        let mut ticket =
            clone_prepared(&g, kind, id).ok_or_else(|| "Ticket does not exist.".to_string())?;
        let base = prepared_base_mut(&mut ticket);
        if base.is_closed() {
            return Err("Ticket does not exist.".to_string());
        }
        if !actor_guid.is_empty() && base.is_assigned_not_to(actor_guid) {
            return Err(format!("Ticket {id} is already assigned to another GM."));
        }
        base.comment = comment;
        Ok(ticket)
    }

    /// Validate and prepare `.ticket <kind> close <id>` (`cs_ticket.cpp:168-202`).
    pub fn prepare_close_like_cpp(
        &self,
        kind: SupportTicketKindLikeCpp,
        id: u32,
        actor_guid: ObjectGuid,
    ) -> Result<PreparedSupportTicketSaveLikeCpp, String> {
        let g = self
            .inner
            .lock()
            .map_err(|_| "SupportMgr lock poisoned.".to_string())?;
        let mut ticket =
            clone_prepared(&g, kind, id).ok_or_else(|| "Ticket does not exist.".to_string())?;
        let base = prepared_base_mut(&mut ticket);
        if base.is_closed() {
            return Err("Ticket does not exist.".to_string());
        }
        if !actor_guid.is_empty() && base.is_assigned_not_to(actor_guid) {
            return Err(format!(
                "Ticket {id} cannot be closed because it is assigned to another GM."
            ));
        }
        base.closed_by = if actor_guid.is_empty() {
            -1
        } else {
            actor_guid.counter().max(1)
        };
        Ok(ticket)
    }

    /// Validate `.ticket <kind> delete <id>` (`cs_ticket.cpp:259-284`).
    pub fn check_deletable_like_cpp(
        &self,
        kind: SupportTicketKindLikeCpp,
        id: u32,
    ) -> Result<SupportTextTicketLikeCpp, String> {
        let g = self
            .inner
            .lock()
            .map_err(|_| "SupportMgr lock poisoned.".to_string())?;
        let ticket =
            clone_prepared(&g, kind, id).ok_or_else(|| "Ticket does not exist.".to_string())?;
        let base = ticket.base().clone();
        if !base.is_closed() {
            return Err("Ticket must be closed before it can be deleted.".to_string());
        }
        Ok(base)
    }

    /// Remove a deleted ticket after DB delete commits.
    pub fn commit_delete_ticket_like_cpp(&self, kind: SupportTicketKindLikeCpp, id: u32) -> bool {
        let Ok(mut g) = self.inner.lock() else {
            return false;
        };
        match kind {
            SupportTicketKindLikeCpp::Bug => g.bugs.remove(&id).is_some(),
            SupportTicketKindLikeCpp::Complaint => g.complaints.remove(&id).is_some(),
            SupportTicketKindLikeCpp::Suggestion => g.suggestions.remove(&id).is_some(),
        }
    }

    /// Commit `.ticket reset <kind>` after DB `DEL_ALL_*` commits (`SupportMgr.cpp:711-749`).
    pub fn commit_reset_kind_like_cpp(&self, kind: SupportTicketKindLikeCpp) {
        let Ok(mut g) = self.inner.lock() else {
            return;
        };
        match kind {
            SupportTicketKindLikeCpp::Bug => {
                g.bugs.clear();
                g.last_bug_id = 0;
            }
            SupportTicketKindLikeCpp::Complaint => {
                g.complaints.clear();
                g.last_complaint_id = 0;
            }
            SupportTicketKindLikeCpp::Suggestion => {
                g.suggestions.clear();
                g.last_suggestion_id = 0;
            }
        }
    }
}

fn clone_prepared(
    g: &SupportMgrInner,
    kind: SupportTicketKindLikeCpp,
    id: u32,
) -> Option<PreparedSupportTicketSaveLikeCpp> {
    match kind {
        SupportTicketKindLikeCpp::Bug => g
            .bugs
            .get(&id)
            .cloned()
            .map(PreparedSupportTicketSaveLikeCpp::Bug),
        SupportTicketKindLikeCpp::Complaint => g
            .complaints
            .get(&id)
            .cloned()
            .map(PreparedSupportTicketSaveLikeCpp::Complaint),
        SupportTicketKindLikeCpp::Suggestion => g
            .suggestions
            .get(&id)
            .cloned()
            .map(PreparedSupportTicketSaveLikeCpp::Suggestion),
    }
}

fn prepared_base_mut(
    ticket: &mut PreparedSupportTicketSaveLikeCpp,
) -> &mut SupportTextTicketLikeCpp {
    match ticket {
        PreparedSupportTicketSaveLikeCpp::Bug(t)
        | PreparedSupportTicketSaveLikeCpp::Suggestion(t) => t,
        PreparedSupportTicketSaveLikeCpp::Complaint(c) => &mut c.base,
    }
}

fn display_name(name: &str, guid: ObjectGuid) -> String {
    if !name.is_empty() {
        name.to_string()
    } else if !guid.is_empty() {
        format!("Player#{}", guid.counter())
    } else {
        "Unknown".to_string()
    }
}

/// Format ticket list / detailed view string matching C++
/// `Ticket::FormatViewMessageString` (`SupportMgr.cpp:157-176, 289-308, 376-395`).
pub fn format_ticket_view_like_cpp(
    ticket: &SupportTextTicketLikeCpp,
    detailed: bool,
    now_unix: i64,
) -> String {
    let age_secs = now_unix.saturating_sub(ticket.create_time).max(0);
    let creator = display_name(&ticket.player_name, ticket.player_guid);
    let mut out = format!(
        "Ticket: {}. Created by: {}. Created: {}s ago.",
        ticket.id, creator, age_secs
    );
    if ticket.is_assigned() {
        let assigned = display_name(&ticket.assigned_to_name, ticket.assigned_to);
        out.push_str(&format!(" Assigned to: {assigned}."));
    }
    if detailed {
        out.push_str(&format!(" Ticket Message: [{}].", ticket.note));
        if !ticket.comment.is_empty() {
            out.push_str(&format!(" GM Comment: [{}].", ticket.comment));
        }
    }
    out
}

/// Format GM broadcast notification matching C++ `Ticket::FormatViewMessageString`
/// (`SupportMgr.cpp:75-89`).
pub fn format_ticket_action_like_cpp(
    ticket: &SupportTextTicketLikeCpp,
    closed_by: Option<&str>,
    assigned_to: Option<&str>,
    unassigned_by: Option<&str>,
    deleted_by: Option<&str>,
) -> String {
    let creator = display_name(&ticket.player_name, ticket.player_guid);
    let mut out = format!("Ticket: {}. Created by: {}.", ticket.id, creator);
    if let Some(name) = closed_by {
        out.push_str(&format!(" Closed by: {name}."));
    }
    if let Some(name) = assigned_to {
        out.push_str(&format!(" Assigned to: {name}."));
    }
    if let Some(name) = unassigned_by {
        out.push_str(&format!(" Unassigned by: {name}."));
    }
    if let Some(name) = deleted_by {
        out.push_str(&format!(" Deleted by: {name}."));
    }
    out
}
