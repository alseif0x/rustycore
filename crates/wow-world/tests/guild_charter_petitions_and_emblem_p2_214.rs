// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.214 integration tests:
//! - Live Guild Charter Petition lifecycle (`CMSG_PETITION_{SHOW_LIST,BUY,SHOW_SIGNATURES,RENAME_GUILD,TURN_IN}`,
//!   `CMSG_OFFER_PETITION`, `CMSG_SIGN_PETITION`): NPC interaction, copper cost, real item `5863`
//!   with `ItemData.Enchantment[0]` petition ID/signature count, COMMIT-fenced DB persistence,
//!   startup hydration, cross-faction/same-account/rollback negative gates, charter destruction &
//!   character-deletion cleanup.
//! - Live Tabard Designer (`CMSG_SAVE_GUILD_EMBLEM`): `NPCFlags1::TABARD_DESIGNER`, 10g cost,
//!   COMMIT-fenced money + emblem persistence, and trailing `SMSG_QUERY_GUILD_INFO_RESPONSE`.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use wow_constants::{ClientOpcodes, DeathState, NPCFlags1, ServerOpcodes, item::EnchantmentSlot};
use wow_core::{ObjectGuid, Position, guid::HighGuid};
use wow_data::{ItemRecord, ItemStore};
use wow_entities::{
    Creature, INVENTORY_SLOT_BAG_0, INVENTORY_SLOT_ITEM_END, INVENTORY_SLOT_ITEM_START, Item,
    MapObjectRecord, Player, PlayerInventoryItem,
};
use wow_map::MapManager;
use wow_packet::WorldPacket;
use wow_persistence::{
    AchievementCriteriaPersistenceOutcomeLikeCpp, ArenaPetPersistenceOutcomeLikeCpp,
    ArenaTeamMemberPersistRowLikeCpp, ArenaTeamPersistRowLikeCpp, ArenaTeamPersistencePortLikeCpp,
    BuyGuildPetitionPersistRequestLikeCpp, CharacterAdministrationLoadOutcomeLikeCpp as AdminLoad,
    CharacterAdministrationMutationOutcomeLikeCpp as AdminMut,
    CharacterAdministrationPersistencePortLikeCpp, CharacterCreatePersistenceRequestLikeCpp,
    CharacterCustomizationPersistenceLikeCpp, CharacterCustomizeCandidateLikeCpp,
    CharacterRenameCandidateLikeCpp, GuildAchievementPersistRowLikeCpp,
    GuildAchievementPersistencePortLikeCpp, GuildBankEventLogPersistRowLikeCpp,
    GuildCreatePersistRequestLikeCpp, GuildCriteriaProgressPersistRowLikeCpp,
    GuildEventLogPersistRowLikeCpp, GuildPersistenceOutcomeLikeCpp, GuildPersistencePortLikeCpp,
    GuildRankPersistRowLikeCpp, LoadedArenaSnapshotLikeCpp, LoadedGuildSnapshotLikeCpp,
    LoadedPetitionRowLikeCpp, LoadedPetitionSignatureRowLikeCpp, LoadedPetitionSnapshotLikeCpp,
    PersistenceFutureLikeCpp, PersistenceOutcomeLikeCpp, PlayerInventoryPersistencePortLikeCpp,
    PlayerInventoryPersistenceRequestLikeCpp, SaveGuildEmblemPersistRequestLikeCpp,
    TurnInGuildPetitionPersistRequestLikeCpp,
};
use wow_social::guild::{
    GUILD_CHARTER_ITEM_ID_LIKE_CPP, GUILD_EMBLEM_COST_COPPER_LIKE_CPP, GuildEmblemError,
    GuildRegistry, PetitionSignResult,
};
use wow_world::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{
    SessionAdmissionPersistenceLikeCpp, SessionHandlerCatalogsLikeCpp,
    SessionPersistencePortsLikeCpp, SessionState,
};
use wow_world::{WorldSession, hydrate_startup_social_state_like_cpp};
use wow_world_character::CharacterLoginHostLikeCpp;
use wow_world_core::session::SessionHubHostLikeCpp;

#[derive(Default)]
struct RecordingGuildPortState {
    fail_next: bool,
    startup_snapshot: LoadedPetitionSnapshotLikeCpp,
    buys: Vec<BuyGuildPetitionPersistRequestLikeCpp>,
    signatures: Vec<(u64, u64, u64, u32)>,
    renames: Vec<(u64, String)>,
    turn_ins: Vec<TurnInGuildPetitionPersistRequestLikeCpp>,
    deleted_by_guid: Vec<u64>,
    deleted_by_owner: Vec<u64>,
    deleted_sigs_by_signer: Vec<u64>,
    emblems: Vec<SaveGuildEmblemPersistRequestLikeCpp>,
}

struct RecordingGuildPort {
    state: Mutex<RecordingGuildPortState>,
}

impl RecordingGuildPort {
    fn new() -> Self {
        Self {
            state: Mutex::new(RecordingGuildPortState::default()),
        }
    }

    fn outcome(&self) -> GuildPersistenceOutcomeLikeCpp {
        let mut s = self.state.lock().unwrap();
        if s.fail_next {
            s.fail_next = false;
            GuildPersistenceOutcomeLikeCpp::DefinitelyRolledBack {
                reason: "injected rollback".into(),
            }
        } else {
            GuildPersistenceOutcomeLikeCpp::Committed
        }
    }
}

impl GuildPersistencePortLikeCpp for RecordingGuildPort {
    fn load_all_guilds_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, Result<LoadedGuildSnapshotLikeCpp, String>> {
        Box::pin(async { Ok(LoadedGuildSnapshotLikeCpp::default()) })
    }
    fn create_guild_like_cpp(
        &self,
        _: GuildCreatePersistRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn disband_guild_like_cpp(
        &self,
        _: u64,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn add_member_like_cpp(
        &self,
        _: u64,
        _: u64,
        _: u8,
        _: Option<GuildEventLogPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn remove_member_like_cpp(
        &self,
        _: u64,
        _: u64,
        _: Option<GuildEventLogPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn update_member_rank_like_cpp(
        &self,
        _: u64,
        _: u64,
        _: u8,
        _: Option<GuildEventLogPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn update_leader_like_cpp(
        &self,
        _: u64,
        _: u64,
        _: u8,
        _: u64,
        _: u8,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn update_motd_like_cpp(
        &self,
        _: u64,
        _: String,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn update_info_text_like_cpp(
        &self,
        _: u64,
        _: String,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn update_member_note_like_cpp(
        &self,
        _: u64,
        _: String,
        _: bool,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn add_rank_like_cpp(
        &self,
        _: u64,
        _: GuildRankPersistRowLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn delete_rank_like_cpp(
        &self,
        _: u64,
        _: u8,
        _: Vec<(u8, u8)>,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn shift_rank_orders_like_cpp(
        &self,
        _: u64,
        _: Vec<(u8, u8)>,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn update_rank_permissions_like_cpp(
        &self,
        _: u64,
        _: GuildRankPersistRowLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn update_emblem_like_cpp(
        &self,
        _: u64,
        _: i32,
        _: i32,
        _: i32,
        _: i32,
        _: i32,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn buy_guild_bank_tab_like_cpp(
        &self,
        _: u64,
        _: u8,
        _: Option<GuildBankEventLogPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn update_guild_bank_tab_info_like_cpp(
        &self,
        _: u64,
        _: u8,
        _: String,
        _: String,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn update_guild_bank_tab_text_like_cpp(
        &self,
        _: u64,
        _: u8,
        _: String,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn update_guild_bank_money_like_cpp(
        &self,
        _: u64,
        _: u64,
        _: Option<(u64, u64)>,
        _: Option<GuildBankEventLogPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn upsert_guild_bank_item_like_cpp(
        &self,
        _: u64,
        _: u8,
        _: u8,
        _: Option<u64>,
        _: Option<(u64, [u32; 8])>,
        _: Option<GuildBankEventLogPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn reset_guild_member_withdrawals_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn load_all_petitions_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, Result<LoadedPetitionSnapshotLikeCpp, String>> {
        let snap = self.state.lock().unwrap().startup_snapshot.clone();
        Box::pin(async move { Ok(snap) })
    }
    fn buy_guild_petition_like_cpp(
        &self,
        request: BuyGuildPetitionPersistRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        let out = self.outcome();
        if out == GuildPersistenceOutcomeLikeCpp::Committed {
            self.state.lock().unwrap().buys.push(request);
        }
        Box::pin(async move { out })
    }
    fn delete_petition_by_guid_like_cpp(
        &self,
        petition_guid_low: u64,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        self.state
            .lock()
            .unwrap()
            .deleted_by_guid
            .push(petition_guid_low);
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn delete_petitions_by_owner_like_cpp(
        &self,
        owner_guid_low: u64,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        self.state
            .lock()
            .unwrap()
            .deleted_by_owner
            .push(owner_guid_low);
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn insert_petition_signature_like_cpp(
        &self,
        owner_guid_low: u64,
        petition_guid_low: u64,
        signer_guid_low: u64,
        signer_account_id: u32,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        let out = self.outcome();
        if out == GuildPersistenceOutcomeLikeCpp::Committed {
            self.state.lock().unwrap().signatures.push((
                owner_guid_low,
                petition_guid_low,
                signer_guid_low,
                signer_account_id,
            ));
        }
        Box::pin(async move { out })
    }
    fn delete_signatures_by_signer_like_cpp(
        &self,
        signer_guid_low: u64,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        self.state
            .lock()
            .unwrap()
            .deleted_sigs_by_signer
            .push(signer_guid_low);
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn update_petition_name_like_cpp(
        &self,
        petition_guid_low: u64,
        new_name: String,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        let out = self.outcome();
        if out == GuildPersistenceOutcomeLikeCpp::Committed {
            self.state
                .lock()
                .unwrap()
                .renames
                .push((petition_guid_low, new_name));
        }
        Box::pin(async move { out })
    }
    fn turn_in_guild_petition_like_cpp(
        &self,
        request: TurnInGuildPetitionPersistRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        let out = self.outcome();
        if out == GuildPersistenceOutcomeLikeCpp::Committed {
            self.state.lock().unwrap().turn_ins.push(request);
        }
        Box::pin(async move { out })
    }
    fn save_guild_emblem_with_money_like_cpp(
        &self,
        request: SaveGuildEmblemPersistRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        let out = self.outcome();
        if out == GuildPersistenceOutcomeLikeCpp::Committed {
            self.state.lock().unwrap().emblems.push(request);
        }
        Box::pin(async move { out })
    }
}

struct NoopGuildAchPort;
impl GuildAchievementPersistencePortLikeCpp for NoopGuildAchPort {
    fn load_guild_achievements_like_cpp(
        &self,
        _: u64,
    ) -> PersistenceFutureLikeCpp<'_, Result<Vec<GuildAchievementPersistRowLikeCpp>, String>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn load_guild_criteria_progress_like_cpp(
        &self,
        _: u64,
    ) -> PersistenceFutureLikeCpp<'_, Result<Vec<GuildCriteriaProgressPersistRowLikeCpp>, String>>
    {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn save_guild_achievements_and_criteria_like_cpp<'a>(
        &'a self,
        _: u64,
        _: &'a [GuildAchievementPersistRowLikeCpp],
        _: &'a [GuildCriteriaProgressPersistRowLikeCpp],
    ) -> PersistenceFutureLikeCpp<'a, AchievementCriteriaPersistenceOutcomeLikeCpp> {
        Box::pin(async { AchievementCriteriaPersistenceOutcomeLikeCpp::Committed })
    }
    fn delete_all_guild_achievements_like_cpp(
        &self,
        _: u64,
    ) -> PersistenceFutureLikeCpp<'_, AchievementCriteriaPersistenceOutcomeLikeCpp> {
        Box::pin(async { AchievementCriteriaPersistenceOutcomeLikeCpp::Committed })
    }
}

struct NoopArenaPort;
impl ArenaTeamPersistencePortLikeCpp for NoopArenaPort {
    fn load_all_arena_teams_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, Result<LoadedArenaSnapshotLikeCpp, String>> {
        Box::pin(async { Ok(LoadedArenaSnapshotLikeCpp::default()) })
    }
    fn create_arena_team_like_cpp(
        &self,
        _: ArenaTeamPersistRowLikeCpp,
        _: u16,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
        Box::pin(async { ArenaPetPersistenceOutcomeLikeCpp::Committed })
    }
    fn delete_arena_team_like_cpp(
        &self,
        _: u32,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
        Box::pin(async { ArenaPetPersistenceOutcomeLikeCpp::Committed })
    }
    fn add_arena_member_like_cpp(
        &self,
        _: u32,
        _: u64,
        _: u16,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
        Box::pin(async { ArenaPetPersistenceOutcomeLikeCpp::Committed })
    }
    fn remove_arena_member_like_cpp(
        &self,
        _: u32,
        _: u64,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
        Box::pin(async { ArenaPetPersistenceOutcomeLikeCpp::Committed })
    }
    fn update_arena_captain_like_cpp(
        &self,
        _: u32,
        _: u64,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
        Box::pin(async { ArenaPetPersistenceOutcomeLikeCpp::Committed })
    }
    fn update_arena_team_name_like_cpp(
        &self,
        _: u32,
        _: String,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
        Box::pin(async { ArenaPetPersistenceOutcomeLikeCpp::Committed })
    }
    fn save_arena_match_stats_like_cpp(
        &self,
        _: ArenaTeamPersistRowLikeCpp,
        _: Vec<ArenaTeamMemberPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
        Box::pin(async { ArenaPetPersistenceOutcomeLikeCpp::Committed })
    }
}

struct OkInventoryPort;
impl PlayerInventoryPersistencePortLikeCpp for OkInventoryPort {
    fn persist_inventory_mutation_like_cpp(
        &self,
        _: PlayerInventoryPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, PersistenceOutcomeLikeCpp> {
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 1 } })
    }
}

struct OkCharAdminPort;
impl CharacterAdministrationPersistencePortLikeCpp for OkCharAdminPort {
    fn find_character_name_like_cpp(&self, _: &str) -> PersistenceFutureLikeCpp<'_, AdminLoad<()>> {
        Box::pin(async { AdminLoad::NotFound })
    }
    fn load_account_character_count_like_cpp(
        &self,
        _: u32,
    ) -> PersistenceFutureLikeCpp<'_, AdminLoad<u64>> {
        Box::pin(async { AdminLoad::Loaded(1) })
    }
    fn create_character_like_cpp(
        &self,
        _: CharacterCreatePersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, AdminMut> {
        Box::pin(async { AdminMut::Applied })
    }
    fn delete_owned_character_like_cpp(
        &self,
        _: u64,
        _: u32,
    ) -> PersistenceFutureLikeCpp<'_, AdminMut> {
        Box::pin(async { AdminMut::Applied })
    }
    fn load_rename_candidate_like_cpp(
        &self,
        _: u64,
        _: &str,
    ) -> PersistenceFutureLikeCpp<'_, AdminLoad<CharacterRenameCandidateLikeCpp>> {
        Box::pin(async { AdminLoad::NotFound })
    }
    fn commit_rename_like_cpp(
        &self,
        _: u64,
        _: &str,
        _: u16,
    ) -> PersistenceFutureLikeCpp<'_, AdminMut> {
        Box::pin(async { AdminMut::Applied })
    }
    fn load_customize_candidate_like_cpp(
        &self,
        _: u64,
    ) -> PersistenceFutureLikeCpp<'_, AdminLoad<CharacterCustomizeCandidateLikeCpp>> {
        Box::pin(async { AdminLoad::NotFound })
    }
    fn commit_customize_like_cpp(
        &self,
        _: u64,
        _: &str,
        _: u16,
        _: Vec<CharacterCustomizationPersistenceLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, AdminMut> {
        Box::pin(async { AdminMut::Applied })
    }
}

async fn dispatch(
    session: &mut WorldSession,
    catalogs: &SessionHandlerCatalogsLikeCpp,
    opcode: ClientOpcodes,
    build: impl FnOnce(&mut WorldPacket),
) {
    let mut pkt = WorldPacket::new_empty();
    build(&mut pkt);
    pkt.reset_read();
    let entry = registered_handler_entries_like_cpp()
        .find(|e| e.opcode == opcode)
        .expect("handler registered");
    (entry.handler)(session, catalogs, pkt).await;
}

fn spawn_npc(maps: &Arc<Mutex<MapManager>>, guid: ObjectGuid, entry: u32, npc_flags: u32) {
    let mut npc = Creature::new(false);
    npc.unit_mut().world_mut().object_mut().create(guid);
    npc.unit_mut().world_mut().object_mut().set_entry(entry);
    let _ = npc.unit_mut().world_mut().set_map(0, 0);
    npc.unit_mut().world_mut().relocate(Position::ZERO);
    npc.unit_mut().world_mut().object_mut().add_to_world();
    npc.unit_mut().set_death_state(DeathState::Alive);
    npc.unit_mut().set_max_health(100);
    npc.unit_mut().set_health(100);
    npc.unit_mut().set_faction(35);
    npc.unit_mut().set_npc_flags_like_cpp(npc_flags);
    npc.set_ai_identity_runtime(entry, 35, npc_flags, 0);
    let mut guard = maps.lock().unwrap();
    guard
        .create_world_map(0, 0)
        .map_mut()
        .insert_map_object_record(MapObjectRecord::new_creature(npc).unwrap())
        .unwrap();
}

#[allow(clippy::too_many_arguments)]
fn make_session(
    guid: ObjectGuid,
    account_id: u32,
    name: &str,
    race: u8,
    money: u64,
    maps: &Arc<Mutex<MapManager>>,
    guild_reg: &Arc<GuildRegistry>,
    guild_port: &Arc<RecordingGuildPort>,
    player_reg: &Arc<PlayerRegistry>,
    item_store: &Arc<ItemStore>,
) -> (WorldSession, flume::Receiver<Vec<u8>>) {
    let (_ptx, prx) = flume::bounded(8);
    let (send_tx, send_rx) = flume::unbounded();
    let (cmd_tx, _cmd_rx) = flume::unbounded();

    let mut player = Player::new(Some(u64::from(account_id)), false);
    player.unit_mut().world_mut().object_mut().create(guid);
    player.unit_mut().world_mut().set_name(name);
    player.unit_mut().set_race(race);
    player.unit_mut().set_class(1);
    player.unit_mut().set_level(80);
    player.unit_mut().set_death_state(DeathState::Alive);
    player.unit_mut().set_max_health(100);
    player.unit_mut().set_health(100);
    player.unit_mut().set_faction(35);
    player.set_money(money);
    let _ = player.unit_mut().world_mut().set_map(0, 0);
    player.unit_mut().world_mut().relocate(Position::ZERO);
    player.unit_mut().world_mut().object_mut().add_to_world();

    let handle = {
        let mut guard = maps.lock().unwrap();
        guard
            .create_world_map(0, 0)
            .map_mut()
            .insert_map_object_record(MapObjectRecord::new_player(player).unwrap())
            .unwrap();
        guard.adopt_active_player_like_cpp(guid).unwrap()
    };

    player_reg.register_or_replace(
        guid,
        PlayerSessionRegistrationLikeCpp {
            identity: PlayerDirectoryIdentityLikeCpp::new_with_bnet(
                name,
                account_id,
                0,
                0,
                race,
                1,
                0,
                2,
                "enUS",
                Some(handle),
            ),
            placement: PlayerDirectoryPlacementLikeCpp {
                map_id: 0,
                instance_id: 0,
                position: Position::ZERO,
                is_in_world: true,
                level: 80,
                is_alive: true,
            },
            active_loot_rolls: Vec::new(),
            realm_send_tx: send_tx.clone(),
            send_tx: send_tx.clone(),
            command_tx: cmd_tx,
            session_phase_tx: detached_session_phase_rail_like_cpp(),
            durable_creature_runtime_commands_like_cpp: Default::default(),
            client_visible_guids_like_cpp: Default::default(),
            client_visible_transports_like_cpp: Default::default(),
            advanced_combat_logging_enabled_like_cpp: Arc::new(AtomicBool::new(false)),
            visibility_refresh_pending_like_cpp: Arc::new(AtomicBool::new(false)),
        },
        Default::default(),
    );

    let mut session = WorldSession::new(
        account_id,
        format!("Acc{account_id}"),
        0,
        2,
        2,
        54_261,
        vec![],
        "enUS".into(),
        prx,
        send_tx.clone(),
        build_dispatch_table(),
    );
    session.set_item_store(Arc::clone(item_store));
    session.set_canonical_map_manager(Arc::clone(maps));
    session.set_player_registry(Arc::clone(player_reg));
    session.set_required_persistence_capabilities_like_cpp(
        SessionPersistencePortsLikeCpp::required_like_cpp(
            SessionAdmissionPersistenceLikeCpp::default()
                .with_character_administration_like_cpp(Arc::new(OkCharAdminPort)),
            Default::default(),
            Default::default(),
            Default::default(),
        ),
    );
    CharacterLoginHostLikeCpp::lifecycle_mut(&mut session)
        .set_player_inventory_persistence_port_like_cpp(Arc::new(OkInventoryPort));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.realm_id = 1;
        core.player_guid = Some(guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = 0;
        core.install_realm_send_channel_for_test(send_tx);
        core.directory.guild_registry = Some(Arc::clone(guild_reg));
        core.directory.guild_persistence =
            Some(Arc::clone(guild_port) as Arc<dyn GuildPersistencePortLikeCpp>);
    }
    session.set_state(SessionState::LoggedIn);
    (session, send_rx)
}

fn drain(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(bytes) = rx.try_recv() {
        if bytes.len() >= 2 {
            out.push((u16::from_le_bytes([bytes[0], bytes[1]]), bytes));
        }
    }
    out
}

#[tokio::test]
async fn guild_charter_petition_lifecycle_persistence_and_tabard_emblem_parity() {
    let maps = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let guild_reg = Arc::new(GuildRegistry::new());
    let guild_port = Arc::new(RecordingGuildPort::new());
    let player_reg = Arc::new(PlayerRegistry::new());
    player_reg.bind_canonical_map_manager(Arc::clone(&maps));
    let catalogs = SessionHandlerCatalogsLikeCpp::default();
    let item_store = Arc::new(ItemStore::from_records([ItemRecord {
        id: GUILD_CHARTER_ITEM_ID_LIKE_CPP,
        class_id: 15,
        subclass_id: 0,
        material: 0,
        inventory_type: 0,
        sheathe_type: 0,
        random_select: 0,
        random_suffix_group_id: 0,
        scaling_stat_distribution_id: 0,
        scaling_stat_value: 0,
    }]));

    // 1. Startup hydration loads persisted petitions & signatures.
    guild_port.state.lock().unwrap().startup_snapshot = LoadedPetitionSnapshotLikeCpp {
        petitions: vec![LoadedPetitionRowLikeCpp {
            petition_guid_low: 77_001,
            owner_guid_low: 77_100,
            owner_account_id: 770,
            owner_race: 1,
            name: "Hydrated Pact".into(),
        }],
        signatures: vec![LoadedPetitionSignatureRowLikeCpp {
            petition_guid_low: 77_001,
            owner_guid_low: 77_100,
            player_guid_low: 77_101,
            player_account_id: 771,
            name: "RestoredSigner".into(),
            level: 80,
            race_id: 1,
            class_id: 2,
            gender: 0,
            zone_id: 1519,
            logout_time: 1_700_000_000,
        }],
    };
    let summary = hydrate_startup_social_state_like_cpp(
        &guild_reg,
        guild_port.as_ref(),
        &NoopGuildAchPort,
        &NoopArenaPort,
        None,
        1,
    )
    .await;
    assert_eq!(summary.petitions_loaded, 1);
    assert_eq!(summary.petition_signatures_loaded, 1);
    let hydrated = guild_reg
        .get_petition(&ObjectGuid::create_item(1, 77_001))
        .expect("hydrated petition");
    assert_eq!(hydrated.title, "Hydrated Pact");
    assert_eq!(hydrated.signatures.len(), 1);

    // 2. Spawn Petitioner & Tabard Designer NPCs.
    let petitioner_guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 461, 1);
    let tabard_guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 5193, 2);
    spawn_npc(&maps, petitioner_guid, 461, NPCFlags1::PETITIONER.bits());
    spawn_npc(&maps, tabard_guid, 5193, NPCFlags1::TABARD_DESIGNER.bits());

    // 3. Wrong NPC ignored; insufficient copper rejected; rollback fails closed.
    let founder_guid = ObjectGuid::create_player(1, 214_001);
    let (mut founder, founder_rx) = make_session(
        founder_guid,
        2140,
        "Founder",
        1,
        500,
        &maps,
        &guild_reg,
        &guild_port,
        &player_reg,
        &item_store,
    );
    dispatch(
        &mut founder,
        &catalogs,
        ClientOpcodes::PetitionShowList,
        |p| {
            p.write_packed_guid(&tabard_guid);
        },
    )
    .await;
    assert!(drain(&founder_rx).is_empty());

    dispatch(
        &mut founder,
        &catalogs,
        ClientOpcodes::PetitionShowList,
        |p| {
            p.write_packed_guid(&petitioner_guid);
        },
    )
    .await;
    assert_eq!(
        drain(&founder_rx)[0].0,
        ServerOpcodes::PetitionShowList as u16
    );

    dispatch(&mut founder, &catalogs, ClientOpcodes::PetitionBuy, |p| {
        p.write_bits(9, 7);
        p.flush_bits();
        p.write_packed_guid(&petitioner_guid);
        p.write_uint32(0);
        p.write_string("Iron Oath");
    })
    .await;
    assert_eq!(drain(&founder_rx)[0].0, ServerOpcodes::BuyFailed as u16);

    maps.lock()
        .unwrap()
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .get_typed_player_mut(founder_guid)
        .unwrap()
        .set_money(151_000);
    guild_port.state.lock().unwrap().fail_next = true;
    dispatch(&mut founder, &catalogs, ClientOpcodes::PetitionBuy, |p| {
        p.write_bits(9, 7);
        p.flush_bits();
        p.write_packed_guid(&petitioner_guid);
        p.write_uint32(0);
        p.write_string("Iron Oath");
    })
    .await;
    assert!(guild_reg.get_petition_by_owner(&founder_guid).is_none());

    // 4. Positive PetitionBuy commits atomically, deducts 1,000c, and creates item 5863.
    dispatch(&mut founder, &catalogs, ClientOpcodes::PetitionBuy, |p| {
        p.write_bits(9, 7);
        p.flush_bits();
        p.write_packed_guid(&petitioner_guid);
        p.write_uint32(0);
        p.write_string("Iron Oath");
    })
    .await;
    let buy_out = drain(&founder_rx);
    assert!(
        buy_out
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::UpdateObject as u16)
    );
    assert!(
        buy_out
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::ItemPushResult as u16)
    );
    let charter_guid = guild_reg
        .get_petition_by_owner(&founder_guid)
        .expect("petition stored")
        .item_guid;
    {
        let g = maps.lock().unwrap();
        let p = g
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(founder_guid)
            .unwrap();
        assert_eq!(p.money(), 150_000);
        let item = p
            .inventory_runtime_like_cpp()
            .item_objects()
            .get(&charter_guid)
            .expect("item 5863 in Player inventory");
        assert_eq!(item.object().entry(), GUILD_CHARTER_ITEM_ID_LIKE_CPP);
        assert_eq!(
            item.data().enchantments[EnchantmentSlot::EnhancementPermanent as usize].id,
            charter_guid.counter() as i32
        );
    }

    // 5. Cross-faction rejected on OfferPetition & SignPetition.
    let horde_guid = ObjectGuid::create_player(1, 214_099);
    let (mut horde, horde_rx) = make_session(
        horde_guid,
        2199,
        "Thrallish",
        2,
        0,
        &maps,
        &guild_reg,
        &guild_port,
        &player_reg,
        &item_store,
    );
    dispatch(&mut founder, &catalogs, ClientOpcodes::OfferPetition, |p| {
        p.write_packed_guid(&charter_guid);
        p.write_packed_guid(&horde_guid);
    })
    .await;
    assert_eq!(
        drain(&founder_rx)[0].0,
        ServerOpcodes::GuildCommandResult as u16
    );
    assert!(drain(&horde_rx).is_empty());

    dispatch(&mut horde, &catalogs, ClientOpcodes::SignPetition, |p| {
        p.write_bytes(&charter_guid.to_raw_bytes());
        p.write_uint8(0);
    })
    .await;
    assert_eq!(
        drain(&horde_rx)[0].0,
        ServerOpcodes::GuildCommandResult as u16
    );

    // 6. Four Alliance signers sign -> charter Enchantment[0].duration increments 1..=4.
    let mut signer_guids = Vec::new();
    for idx in 1..=4u32 {
        let s_guid = ObjectGuid::create_player(1, 214_100 + i64::from(idx));
        signer_guids.push(s_guid);
        let (mut signer, signer_rx) = make_session(
            s_guid,
            2140 + idx,
            &format!("Ally{idx}"),
            1,
            0,
            &maps,
            &guild_reg,
            &guild_port,
            &player_reg,
            &item_store,
        );
        dispatch(&mut founder, &catalogs, ClientOpcodes::OfferPetition, |p| {
            p.write_packed_guid(&charter_guid);
            p.write_packed_guid(&s_guid);
        })
        .await;
        assert_eq!(
            drain(&signer_rx)[0].0,
            ServerOpcodes::PetitionShowSignatures as u16
        );
        dispatch(&mut signer, &catalogs, ClientOpcodes::SignPetition, |p| {
            p.write_bytes(&charter_guid.to_raw_bytes());
            p.write_uint8(0);
        })
        .await;
        assert_eq!(
            drain(&signer_rx)[0].0,
            ServerOpcodes::PetitionSignResults as u16
        );
        let f_out = drain(&founder_rx);
        assert!(
            f_out
                .iter()
                .any(|(op, _)| *op == ServerOpcodes::PetitionSignResults as u16)
        );
        assert!(
            f_out
                .iter()
                .any(|(op, _)| *op == ServerOpcodes::UpdateObject as u16)
        );
        let dur = maps
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(founder_guid)
            .unwrap()
            .inventory_runtime_like_cpp()
            .item_objects()
            .get(&charter_guid)
            .unwrap()
            .data()
            .enchantments[EnchantmentSlot::EnhancementPermanent as usize]
            .duration;
        assert_eq!(dur, idx);
    }

    // Same-account alt receives PetitionSignResult::AlreadySigned (1).
    let alt_guid = ObjectGuid::create_player(1, 214_199);
    let (mut alt, alt_rx) = make_session(
        alt_guid,
        2141,
        "Ally1Alt",
        1,
        0,
        &maps,
        &guild_reg,
        &guild_port,
        &player_reg,
        &item_store,
    );
    dispatch(&mut alt, &catalogs, ClientOpcodes::SignPetition, |p| {
        p.write_bytes(&charter_guid.to_raw_bytes());
        p.write_uint8(0);
    })
    .await;
    let alt_out = drain(&alt_rx);
    assert_eq!(alt_out[0].0, ServerOpcodes::PetitionSignResults as u16);
    let mut r = WorldPacket::from_bytes(&alt_out[0].1);
    let _ = r.read_uint16().unwrap();
    let _ = r.read_packed_guid().unwrap();
    let _ = r.read_packed_guid().unwrap();
    assert_eq!(
        r.read_bits(4).unwrap(),
        PetitionSignResult::AlreadySigned as u32
    );
    drain(&founder_rx);

    // 7. Rename + rollback-guarded TurnInPetition -> destroys item 5863 & syncs online signers.
    dispatch(
        &mut founder,
        &catalogs,
        ClientOpcodes::PetitionRenameGuild,
        |p| {
            p.write_packed_guid(&charter_guid);
            p.write_bits(12, 7);
            p.flush_bits();
            p.write_string("Silver Crown");
        },
    )
    .await;
    assert_eq!(
        drain(&founder_rx)[0].0,
        ServerOpcodes::PetitionRenameGuildResponse as u16
    );
    guild_port.state.lock().unwrap().fail_next = true;
    dispatch(
        &mut founder,
        &catalogs,
        ClientOpcodes::TurnInPetition,
        |p| {
            p.write_packed_guid(&charter_guid);
        },
    )
    .await;
    assert!(guild_reg.get_by_name("Silver Crown").is_none());

    dispatch(
        &mut founder,
        &catalogs,
        ClientOpcodes::TurnInPetition,
        |p| {
            p.write_packed_guid(&charter_guid);
        },
    )
    .await;
    let turn_out = drain(&founder_rx);
    assert!(
        turn_out
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::GuildCommandResult as u16)
    );
    assert!(
        turn_out
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::TurnInPetitionResult as u16)
    );
    let created = guild_reg
        .get_by_name("Silver Crown")
        .expect("guild created");
    assert_eq!(created.members.len(), 5);
    assert!(guild_reg.get_petition(&charter_guid).is_none());
    {
        let g = maps.lock().unwrap();
        let map = g.find_map(0, 0).unwrap().map();
        assert!(
            !map.get_typed_player(founder_guid)
                .unwrap()
                .inventory_runtime_like_cpp()
                .item_objects()
                .contains_key(&charter_guid)
        );
        for s_guid in &signer_guids {
            assert_eq!(
                map.get_typed_player(*s_guid)
                    .unwrap()
                    .gameplay_state()
                    .guild
                    .guild_id,
                Some(created.id)
            );
        }
    }

    // 8. Tabard Designer (`CMSG_SAVE_GUILD_EMBLEM`): InvalidVendor -> Success + 10g debit + QueryGuildInfoResponse.
    dispatch(
        &mut founder,
        &catalogs,
        ClientOpcodes::SaveGuildEmblem,
        |p| {
            p.write_packed_guid(&petitioner_guid);
            p.write_int32(5);
            p.write_int32(2);
            p.write_int32(3);
            p.write_int32(4);
            p.write_int32(1);
        },
    )
    .await;
    let bad_vendor = drain(&founder_rx);
    assert_eq!(bad_vendor[0].0, ServerOpcodes::PlayerSaveGuildEmblem as u16);
    assert_eq!(
        i32::from_le_bytes(bad_vendor[0].1[2..6].try_into().unwrap()),
        GuildEmblemError::InvalidVendor as i32
    );

    dispatch(
        &mut founder,
        &catalogs,
        ClientOpcodes::SaveGuildEmblem,
        |p| {
            p.write_packed_guid(&tabard_guid);
            p.write_int32(5);
            p.write_int32(2);
            p.write_int32(3);
            p.write_int32(4);
            p.write_int32(1);
        },
    )
    .await;
    let emb_out = drain(&founder_rx);
    assert!(
        emb_out
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::PlayerSaveGuildEmblem as u16)
    );
    assert!(
        emb_out
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::QueryGuildInfoResponse as u16)
    );
    assert_eq!(
        maps.lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(founder_guid)
            .unwrap()
            .money(),
        150_000 - GUILD_EMBLEM_COST_COPPER_LIKE_CPP
    );
}

#[tokio::test]
async fn charter_item_destroy_and_char_delete_clean_up_petitions_and_signatures() {
    let maps = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let guild_reg = Arc::new(GuildRegistry::new());
    let guild_port = Arc::new(RecordingGuildPort::new());
    let player_reg = Arc::new(PlayerRegistry::new());
    player_reg.bind_canonical_map_manager(Arc::clone(&maps));
    let catalogs = SessionHandlerCatalogsLikeCpp::default();
    let item_store = Arc::new(ItemStore::from_records([ItemRecord {
        id: GUILD_CHARTER_ITEM_ID_LIKE_CPP,
        class_id: 15,
        subclass_id: 0,
        material: 0,
        inventory_type: 0,
        sheathe_type: 0,
        random_select: 0,
        random_suffix_group_id: 0,
        scaling_stat_distribution_id: 0,
        scaling_stat_value: 0,
    }]));
    let petitioner_guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 461, 3);
    spawn_npc(&maps, petitioner_guid, 461, NPCFlags1::PETITIONER.bits());

    let owner1_guid = ObjectGuid::create_player(1, 214_201);
    let (mut owner1, owner1_rx) = make_session(
        owner1_guid,
        2201,
        "Destroyer",
        1,
        5_000,
        &maps,
        &guild_reg,
        &guild_port,
        &player_reg,
        &item_store,
    );
    dispatch(&mut owner1, &catalogs, ClientOpcodes::PetitionBuy, |p| {
        p.write_bits(9, 7);
        p.flush_bits();
        p.write_packed_guid(&petitioner_guid);
        p.write_uint32(0);
        p.write_string("Doomed Co");
    })
    .await;
    drain(&owner1_rx);
    let charter1 = guild_reg
        .get_petition_by_owner(&owner1_guid)
        .expect("petition1")
        .item_guid;

    dispatch(&mut owner1, &catalogs, ClientOpcodes::DestroyItem, |p| {
        p.write_uint32(1);
        p.write_uint8(INVENTORY_SLOT_BAG_0);
        p.write_uint8(INVENTORY_SLOT_ITEM_START);
    })
    .await;
    assert!(guild_reg.get_petition(&charter1).is_none());
    assert!(
        guild_port
            .state
            .lock()
            .unwrap()
            .deleted_by_guid
            .contains(&(charter1.counter() as u64))
    );

    // Full backpack rejects PetitionBuy with InventoryChangeFailure(InvFull).
    {
        let mut g = maps.lock().unwrap();
        let p = g
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(owner1_guid)
            .unwrap();
        let inv = p.inventory_runtime_mut_like_cpp();
        for slot in INVENTORY_SLOT_ITEM_START..INVENTORY_SLOT_ITEM_END {
            let dummy_guid = ObjectGuid::create_item(1, 900_000 + i64::from(slot));
            let mut item = Item::new(0);
            item.object_mut().create(dummy_guid);
            item.object_mut().set_entry(6948);
            item.set_owner_guid(owner1_guid);
            item.set_contained_in(owner1_guid);
            item.set_slot(slot);
            item.set_count(1);
            inv.store_item_object_like_cpp(item);
            inv.store_item_in_slot_like_cpp(
                slot,
                PlayerInventoryItem {
                    guid: dummy_guid,
                    entry_id: 6948,
                    db_guid: dummy_guid.counter() as u64,
                    inventory_type: None,
                },
            );
        }
    }
    drain(&owner1_rx);
    dispatch(&mut owner1, &catalogs, ClientOpcodes::PetitionBuy, |p| {
        p.write_bits(8, 7);
        p.flush_bits();
        p.write_packed_guid(&petitioner_guid);
        p.write_uint32(0);
        p.write_string("Full Bag");
    })
    .await;
    assert_eq!(
        drain(&owner1_rx)[0].0,
        ServerOpcodes::InventoryChangeFailure as u16
    );

    // Character delete cleans up signer's signatures and notifies online owner.
    let owner2_guid = ObjectGuid::create_player(1, 214_202);
    let (mut owner2, owner2_rx) = make_session(
        owner2_guid,
        2202,
        "Keeper",
        1,
        5_000,
        &maps,
        &guild_reg,
        &guild_port,
        &player_reg,
        &item_store,
    );
    dispatch(&mut owner2, &catalogs, ClientOpcodes::PetitionBuy, |p| {
        p.write_bits(10, 7);
        p.flush_bits();
        p.write_packed_guid(&petitioner_guid);
        p.write_uint32(0);
        p.write_string("Keepers Co");
    })
    .await;
    drain(&owner2_rx);
    let charter2 = guild_reg
        .get_petition_by_owner(&owner2_guid)
        .expect("petition2")
        .item_guid;

    let doomed_signer_guid = ObjectGuid::create_player(1, 214_203);
    let (mut doomed, _) = make_session(
        doomed_signer_guid,
        2203,
        "DoomedSigner",
        1,
        5_000,
        &maps,
        &guild_reg,
        &guild_port,
        &player_reg,
        &item_store,
    );
    dispatch(&mut doomed, &catalogs, ClientOpcodes::SignPetition, |p| {
        p.write_bytes(&charter2.to_raw_bytes());
        p.write_uint8(0);
    })
    .await;
    assert_eq!(
        guild_reg.get_petition(&charter2).unwrap().signatures.len(),
        1
    );
    drain(&owner2_rx);

    SessionHubHostLikeCpp::core_mut(&mut doomed).set_legit_characters(vec![doomed_signer_guid]);
    doomed.set_state(SessionState::Authed);
    dispatch(&mut doomed, &catalogs, ClientOpcodes::CharDelete, |p| {
        p.write_packed_guid(&doomed_signer_guid);
    })
    .await;

    assert_eq!(
        guild_reg.get_petition(&charter2).unwrap().signatures.len(),
        0
    );
    assert!(
        drain(&owner2_rx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::QueryPetitionResponse as u16)
    );
    assert!(
        guild_port
            .state
            .lock()
            .unwrap()
            .deleted_by_owner
            .contains(&(doomed_signer_guid.counter() as u64))
    );
    assert!(
        guild_port
            .state
            .lock()
            .unwrap()
            .deleted_sigs_by_signer
            .contains(&(doomed_signer_guid.counter() as u64))
    );
}
