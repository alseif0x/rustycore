// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

use wow_core::ObjectGuid;

use super::*;

fn seed(low: i64, name: &str) -> GuildMemberSeed {
    GuildMemberSeed {
        guid: ObjectGuid::create_player(1, low),
        account_id: low as u32,
        name: name.to_owned(),
        level: 80,
        class_id: 1,
        race_id: 1,
        gender: 0,
        area_id: 12,
        online: true,
        now_unix: 1_700_000_000,
    }
}

#[test]
fn create_guild_initializes_default_ranks_and_rejects_duplicates() {
    let reg = GuildRegistry::new();
    let leader = seed(1, "Arthas");
    let guild = reg
        .create_guild("Silver Hand", leader.clone(), 1_700_000_000)
        .expect("create guild");

    assert_eq!(guild.ranks.len(), 5);
    assert_eq!(guild.ranks[0].rank_id, GUILD_RANK_GUILD_MASTER);
    assert_eq!(guild.ranks[0].rights, rank_rights::ALL);
    assert_eq!(
        guild.ranks[0].bank_money_per_day,
        GUILD_WITHDRAW_MONEY_UNLIMITED
    );
    assert_eq!(reg.guild_id_for_player(&leader.guid), Some(guild.id));
    assert_eq!(reg.get_by_name("silver hand").unwrap().id, guild.id);

    // Leader already in guild -> AlreadyInGuild
    let err = reg
        .create_guild("Another", leader, 1_700_000_001)
        .expect_err("already in guild");
    assert_eq!(err.error, GuildCommandError::AlreadyInGuild);

    // Case-insensitive name collision -> NameExistsS
    let err = reg
        .create_guild("SILVER HAND", seed(2, "Uther"), 1_700_000_001)
        .expect_err("name collision");
    assert_eq!(err.error, GuildCommandError::NameExistsS);
}

#[test]
fn invite_accept_promote_demote_remove_and_leader_transfer_enforce_cpp_rules() {
    let reg = GuildRegistry::new();
    let gm = seed(10, "Leader");
    let officer = seed(11, "OfficerOne");
    let rookie = seed(12, "Rookie");
    let guild = reg.create_guild("Vanguard", gm.clone(), 100).unwrap();

    // Cross-faction invite fails closed.
    let err = reg
        .invite_member(gm.guid, officer.guid, &officer.name, false, 101)
        .expect_err("cross faction");
    assert_eq!(err.error, GuildCommandError::NotAllied);

    // Valid invite & accept -> lands in lowest rank (Initiate = 4).
    reg.invite_member(gm.guid, officer.guid, &officer.name, true, 102)
        .unwrap();
    let (gid, member, _) = reg.accept_invite(officer.clone()).unwrap();
    assert_eq!(gid, guild.id);
    assert_eq!(member.rank_id, 4);

    // Initiate cannot invite another player.
    let err = reg
        .invite_member(officer.guid, rookie.guid, &rookie.name, true, 103)
        .expect_err("no invite right");
    assert_eq!(err.error, GuildCommandError::PermissionsOrLeaderLeave);

    // GM assigns OfficerOne to Officer (order 1).
    let assigned = reg
        .assign_member_rank(gm.guid, officer.guid, 1, 104)
        .unwrap();
    assert_eq!(assigned.new_rank_id, 1);
    assert!(assigned.promoted);

    // Officer invites Rookie; Rookie accepts at order 4.
    reg.invite_member(officer.guid, rookie.guid, &rookie.name, true, 105)
        .unwrap();
    reg.accept_invite(rookie.clone()).unwrap();

    // Officer cannot promote Rookie to Officer (equal to actor order 1).
    let err = reg
        .assign_member_rank(officer.guid, rookie.guid, 1, 106)
        .expect_err("cannot assign equal rank");
    assert_eq!(err.error, GuildCommandError::RankTooHighS);

    // Officer promotes Rookie 4 -> 3 -> demotes 3 -> 4.
    let p = reg
        .change_member_rank_step(officer.guid, rookie.guid, true, 107)
        .unwrap();
    assert_eq!(p.new_rank_id, 3);
    let d = reg
        .change_member_rank_step(officer.guid, rookie.guid, false, 108)
        .unwrap();
    assert_eq!(d.new_rank_id, 4);

    // Cannot demote below lowest rank.
    let err = reg
        .change_member_rank_step(officer.guid, rookie.guid, false, 109)
        .expect_err("already lowest");
    assert_eq!(err.error, GuildCommandError::RankTooLowS);

    // Officer cannot remove Guild Master.
    let err = reg
        .remove_member(officer.guid, gm.guid, 110)
        .expect_err("cannot kick GM");
    assert_eq!(err.error, GuildCommandError::PermissionsOrLeaderLeave);

    // Officer kicks Rookie.
    let (_, remover, removed, _) = reg.remove_member(officer.guid, rookie.guid, 111).unwrap();
    assert_eq!(remover, "OfficerOne");
    assert_eq!(removed, "Rookie");
    assert_eq!(reg.guild_id_for_player(&rookie.guid), None);

    // GM cannot leave while OfficerOne is still a member.
    let err = reg.leave_guild(gm.guid, 112).expect_err("GM cannot leave");
    assert_eq!(err.error, GuildCommandError::PermissionsOrLeaderLeave);

    // Transfer GM -> OfficerOne; old GM drops to rank 1, new GM gets rank 0.
    let transfer = reg.set_guild_master(gm.guid, "officerone").unwrap();
    assert_eq!(transfer.new_leader_guid, officer.guid);
    assert_eq!(transfer.old_leader_new_rank, 1);

    // Old GM leaves cleanly; new GM (last member) leaves -> guild disbanded!
    assert!(matches!(
        reg.leave_guild(gm.guid, 113).unwrap(),
        GuildLeaveOutcome::Left { .. }
    ));
    assert!(matches!(
        reg.leave_guild(officer.guid, 114).unwrap(),
        GuildLeaveOutcome::Disbanded { .. }
    ));
    assert_eq!(reg.guild_count(), 0);
}

#[test]
fn rank_management_motd_notes_emblem_and_event_log_cap_work() {
    let reg = GuildRegistry::new();
    let gm = seed(20, "Master");
    let guild = reg.create_guild("Order", gm.clone(), 200).unwrap();

    // Add 5 ranks to reach GUILD_RANKS_MAX_COUNT (10), then 11th rejects.
    for i in 0..5 {
        reg.add_rank(gm.guid, &format!("Rank{i}")).unwrap();
    }
    let err = reg.add_rank(gm.guid, "TooMany").expect_err("max 10 ranks");
    assert_eq!(err.error, GuildCommandError::RanksLocked);

    // Shift rank order 2 up -> swaps with order 1.
    let (_, ranks, _) = reg.shift_rank(gm.guid, 2, true).unwrap();
    assert_eq!(ranks[1].name, "Veteran");
    assert_eq!(ranks[2].name, "Officer");

    // Delete unused rank at order 9 succeeds; deleting GM rank 0 rejects.
    reg.delete_rank(gm.guid, 9).unwrap();
    let err = reg.delete_rank(gm.guid, 0).expect_err("cannot delete GM");
    assert_eq!(err.error, GuildCommandError::RanksLocked);

    // MOTD, Info, Notes, and Emblem.
    let (_, motd, _) = reg.update_motd(gm.guid, "Raid at 20:00").unwrap();
    assert_eq!(motd, "Raid at 20:00");
    let (_, info) = reg.update_info_text(gm.guid, "Northrend raiders").unwrap();
    assert_eq!(info, "Northrend raiders");
    let (_, pub_note, _) = reg
        .set_member_note(gm.guid, gm.guid, "Main Tank", true)
        .unwrap();
    assert_eq!(pub_note, "Main Tank");
    let (_, off_note, _) = reg
        .set_member_note(gm.guid, gm.guid, "Loot council", false)
        .unwrap();
    assert_eq!(off_note, "Loot council");

    let bad_emblem = GuildEmblemInfo {
        style: 999,
        ..Default::default()
    };
    assert_eq!(
        reg.set_emblem(gm.guid, bad_emblem).unwrap_err(),
        GuildEmblemError::InvalidTabardColors
    );
    let good_emblem = GuildEmblemInfo {
        style: 5,
        color: 2,
        border_style: 3,
        border_color: 4,
        background_color: 1,
    };
    reg.set_emblem(gm.guid, good_emblem).unwrap();
    let snap = reg.get_by_id(guild.id).unwrap();
    assert_eq!(snap.emblem, good_emblem);

    // Circular event log caps at GUILD_EVENTLOG_MAX_RECORDS (100).
    let mut g = snap;
    for i in 0..120u64 {
        g.append_event_log(
            GuildEventLogType::JoinGuild,
            gm.guid,
            ObjectGuid::EMPTY,
            4,
            1000 + i,
        );
    }
    assert_eq!(g.event_log.len(), GUILD_EVENTLOG_MAX_RECORDS);
    assert_eq!(g.event_log.front().unwrap().timestamp, 1020);
}

#[test]
fn concurrent_accept_invite_vs_disband_never_strands_player_guild() {
    use std::sync::Barrier;

    let reg = GuildRegistry::new();
    for round in 0..120i64 {
        let gm = seed(10_000 + round * 2, &format!("Leader{round}"));
        let invitee = seed(10_001 + round * 2, &format!("Invitee{round}"));
        let guild_name = format!("RaceGuild{round}");
        let guild = reg
            .create_guild(&guild_name, gm.clone(), 1_700_000_000)
            .expect("create guild");
        reg.invite_member(gm.guid, invitee.guid, &invitee.name, true, 1_700_000_001)
            .expect("invite member");

        let barrier = Barrier::new(2);
        std::thread::scope(|s| {
            let reg_ref = &reg;
            let barrier_ref = &barrier;
            let gm_guid = gm.guid;
            let inv_seed = invitee.clone();
            let t_disband = s.spawn(move || {
                barrier_ref.wait();
                reg_ref.disband_guild(gm_guid)
            });
            let t_accept = s.spawn(move || {
                barrier_ref.wait();
                reg_ref.accept_invite(inv_seed)
            });
            let disband_res = t_disband.join().expect("disband thread");
            let accept_res = t_accept.join().expect("accept thread");
            assert!(disband_res.is_ok(), "leader disband must succeed");
            // Either accept won before disband (and disband then removed invitee)
            // or disband won first (and accept returned Err). In BOTH outcomes,
            // neither GM nor invitee may remain stranded in `player_guild`.
            let _ = accept_res;
        });

        assert!(reg.get_by_id(guild.id).is_none());
        assert_eq!(reg.guild_id_for_player(&gm.guid), None);
        assert_eq!(
            reg.guild_id_for_player(&invitee.guid),
            None,
            "invitee must never be permanently locked to disbanded guild on round {round}"
        );
        assert_eq!(reg.pending_invite_for(&invitee.guid), None);

        // Invitee must immediately be able to found a fresh guild after the race.
        let fresh = reg
            .create_guild(
                &format!("FreshGuild{round}"),
                invitee.clone(),
                1_700_000_002,
            )
            .expect("invitee not stranded");
        reg.disband_guild(invitee.guid).expect("cleanup fresh");
        assert!(reg.get_by_id(fresh.id).is_none());
    }
    assert_eq!(reg.guild_count(), 0);
}

#[test]
fn concurrent_create_guild_same_name_never_orphans_guild() {
    use std::sync::Barrier;

    let reg = GuildRegistry::new();
    let barrier = Barrier::new(4);
    let mut successes = 0usize;

    std::thread::scope(|s| {
        let mut handles = Vec::new();
        for idx in 0..4i64 {
            let reg_ref = &reg;
            let barrier_ref = &barrier;
            handles.push(s.spawn(move || {
                let leader = seed(50_000 + idx, &format!("Founder{idx}"));
                barrier_ref.wait();
                reg_ref.create_guild("Single Winner", leader, 1_700_000_000)
            }));
        }
        for handle in handles {
            if handle.join().expect("create thread").is_ok() {
                successes += 1;
            }
        }
    });

    assert_eq!(
        successes, 1,
        "exactly one concurrent creator may win the name"
    );
    assert_eq!(reg.guild_count(), 1, "no orphan guilds may remain");
    let winner = reg.get_by_name("single winner").expect("winning guild");
    assert_eq!(
        reg.guild_id_for_player(&winner.leader_guid),
        Some(winner.id)
    );
}

#[test]
fn hydrated_guild_bank_item_guids_advance_allocator_past_max() {
    let reg = GuildRegistry::new();
    let mut guild = Guild::new_with_default_ranks(7, "VaultKeepers".into(), seed(700, "GM"), 100);
    let mut tab = GuildBankTabLikeCpp {
        tab_id: 0,
        ..GuildBankTabLikeCpp::default()
    };
    tab.slots.insert(
        0,
        GuildBankSlotItemLikeCpp {
            item_guid: ObjectGuid::create_item(1, 0x4000_0123),
            item_entry: 36_913,
            count: 20,
            max_stack: 20,
        },
    );
    guild.hydrate_bank_state_like_cpp(vec![tab], VecDeque::new());
    reg.insert_loaded_guild(guild);

    let fallback_guid = reg.allocate_bank_item_guid_like_cpp(1);
    assert!(
        fallback_guid.counter() > 0x4000_0123,
        "fallback allocator must advance past hydrated bank item GUID"
    );

    let seeded = Arc::new(ObjectGuidGenerator::new(HighGuid::Item, 900_000));
    reg.set_item_guid_generator_like_cpp(seeded);
    let seeded_guid = reg.allocate_bank_item_guid_like_cpp(1);
    assert_eq!(seeded_guid.counter(), 900_000);
}
