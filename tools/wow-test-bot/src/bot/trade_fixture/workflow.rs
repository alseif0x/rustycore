// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Trade fixture journal recovery, preparation, session orchestration, and cleanup.

use super::*;

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub(crate) struct TradeFixtureRecord {
    pub(crate) version: u32,
    pub(crate) kind: String,
    pub(crate) created_by_pid: u32,
    pub(crate) plan: TradeFixturePlan,
}

pub(crate) fn validate_trade_journal_contract() -> Result<PathBuf> {
    let path = loot_race::configured_fixture_journal_path()?;
    if fs::symlink_metadata(&path).is_ok() {
        bail!(
            "pending fixture journal {} exists; run --recover-trade-fixture before another QA run",
            path.display()
        );
    }
    let marker = loot_race::cleanup_marker_path(&path);
    if fs::symlink_metadata(&marker).is_ok() {
        bail!(
            "stale cleanup marker {} exists; each QA run must use a fresh journal path",
            marker.display()
        );
    }
    Ok(path)
}

fn persist_trade_record(path: &std::path::Path, plan: &TradeFixturePlan) -> Result<()> {
    let record = TradeFixtureRecord {
        version: TRADE_FIXTURE_RECORD_VERSION,
        kind: TRADE_FIXTURE_RECORD_KIND.to_string(),
        created_by_pid: std::process::id(),
        plan: plan.clone(),
    };
    let payload = serde_json::to_vec_pretty(&record).context("Serialize trade fixture record")?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .with_context(|| format!("Create trade fixture record {}", path.display()))?;
    file.write_all(&payload)
        .and_then(|()| file.write_all(b"\n"))
        .context("Write trade fixture record")?;
    file.sync_all().context("fsync trade fixture record")?;
    loot_race::sync_parent_directory(path)
}

fn load_trade_record(path: &std::path::Path) -> Result<TradeFixturePlan> {
    use std::os::unix::fs::MetadataExt;
    let metadata = fs::symlink_metadata(path)
        .with_context(|| format!("Inspect pending fixture journal {}", path.display()))?;
    if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.mode() & 0o777 != 0o600
    {
        bail!("pending fixture journal must be a regular non-symlink 0600 file");
    }
    let record: TradeFixtureRecord = serde_json::from_slice(
        &fs::read(path).with_context(|| format!("Read fixture journal {}", path.display()))?,
    )
    .context("Parse trade fixture record (is this a loot journal? use --recover-loot-fixture)")?;
    parse_trade_record(record)
}

pub(crate) fn parse_trade_record(record: TradeFixtureRecord) -> Result<TradeFixturePlan> {
    if record.version != TRADE_FIXTURE_RECORD_VERSION || record.kind != TRADE_FIXTURE_RECORD_KIND {
        bail!(
            "fixture journal is {} v{}, expected {TRADE_FIXTURE_RECORD_KIND} v{TRADE_FIXTURE_RECORD_VERSION}",
            record.kind,
            record.version
        );
    }
    Ok(record.plan)
}

/// Restore from a pending record (if any), then publish the cleanup marker.
pub(crate) async fn recover_pending_trade_fixture_if_present() -> Result<bool> {
    let path = loot_race::configured_fixture_journal_path()?;
    if fs::symlink_metadata(&path).is_err() {
        return Ok(false);
    }
    tokio::task::spawn_blocking(move || -> Result<()> {
        let plan = load_trade_record(&path)?;
        cleanup_trade_fixture(&plan, Duration::from_secs(90))?;
        loot_race::FixtureJournal { path }.complete()
    })
    .await
    .map_err(|error| anyhow!("trade fixture recovery worker join failed: {error}"))??;
    Ok(true)
}

pub(crate) async fn finish_guarded_trade_result(
    result: Result<Vec<BotRunResult>>,
) -> Result<Vec<BotRunResult>> {
    match result {
        Ok(results) => Ok(results),
        Err(primary) => match recover_pending_trade_fixture_if_present().await {
            Ok(true) => Err(primary.context(
                "trade workflow failed; the pending trade fixture was restored before exit",
            )),
            Ok(false) => Err(primary),
            Err(recovery) => bail!(
                "trade workflow failed ({primary:#}) and fixture recovery also failed ({recovery:#}); run --recover-trade-fixture with the same WOW_BOT_FIXTURE_JOURNAL"
            ),
        },
    }
}

// ─── Fixture setup ──────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub(crate) struct TradeFixture {
    pub(crate) plan: TradeFixturePlan,
    pub(crate) journal: PathBuf,
}

pub(crate) fn prepare_trade_fixture(
    bots: &[config::BotConfig; 2],
    cli: &TradeSmokeCli,
    journal: PathBuf,
) -> Result<TradeFixture> {
    let mut conn = trade_characters_conn()?;
    for bot in bots {
        validate_local_bot_character_owner(&mut conn, bot)?;
    }
    let initiator = load_trade_snapshot(&mut conn, &bots[0])?;
    let receiver = load_trade_snapshot(&mut conn, &bots[1])?;
    let initiator_inventory =
        load_trade_inventory_facts(&mut conn, initiator.character_guid, cli.item_entry)?;
    let receiver_inventory =
        load_trade_inventory_facts(&mut conn, receiver.character_guid, cli.item_entry)?;
    let max_item_guid: u64 = conn
        .query_first("SELECT COALESCE(MAX(guid), 0) FROM item_instance")
        .map_err(|error| anyhow!("Load max item guid: {error}"))?
        .unwrap_or(0);
    let plan = plan_trade_fixture(
        cli,
        initiator,
        receiver,
        &initiator_inventory,
        &receiver_inventory,
        max_item_guid,
    )?;

    // Record first: from here on every exit path can restore exactly.
    persist_trade_record(&journal, &plan)?;
    let applied = (|| -> Result<()> {
        let mut transaction = conn
            .start_transaction(mysql::TxOpts::default())
            .map_err(|error| anyhow!("Start trade fixture transaction: {error}"))?;
        let online: Vec<u64> = transaction
            .exec_map(
                "SELECT guid FROM characters WHERE guid IN (?, ?) AND online <> 0 FOR UPDATE",
                (plan.initiator.character_guid, plan.receiver.character_guid),
                |guid: u64| guid,
            )
            .map_err(|error| anyhow!("Lock trade characters: {error}"))?;
        if !online.is_empty() {
            bail!("trade characters {online:?} came online during fixture setup");
        }
        exec_statements(
            &mut transaction,
            trade_fixture_setup_statements(&plan),
            "Trade fixture setup",
        )?;
        transaction
            .commit()
            .map_err(|error| anyhow!("Commit trade fixture: {error}"))
    })();
    if let Err(error) = applied {
        let restore = cleanup_trade_fixture(&plan, Duration::from_secs(10))
            .and_then(|()| loot_race::FixtureJournal { path: journal }.complete());
        return match restore {
            Ok(()) => Err(error.context("trade fixture setup failed and was rolled back")),
            Err(restore_error) => bail!(
                "trade fixture setup failed ({error:#}) and restore failed ({restore_error:#})"
            ),
        };
    }
    info!(
        "Trade fixture: item {}/entry {} in initiator {} backpack slot {}; money {}->{} / {}->{}; receiver {} at ({:.2},{:.2},{:.2}) map {}",
        plan.item_guid,
        plan.item_entry,
        plan.initiator.character_guid,
        plan.item_slot,
        plan.initiator.money,
        plan.initiator_money,
        plan.receiver.money,
        plan.receiver_money,
        plan.receiver.character_guid,
        plan.receiver_position.x,
        plan.receiver_position.y,
        plan.receiver_position.z,
        plan.receiver_position.map_id
    );
    if let Some(fixture) = &plan.bag_destination {
        info!(
            "Trade bag-destination fixture: receiver {} bag {} (entry {}) in slot {}; {} filler(s) fill the free backpack slots; the traded item must persist inside bag {} slot 0",
            plan.receiver.character_guid,
            fixture.bag_guid,
            TRADE_BAG_ENTRY,
            fixture.bag_slot,
            fixture.fillers.len(),
            fixture.bag_guid
        );
    }
    Ok(TradeFixture { plan, journal })
}

fn cleanup_and_complete(fixture: &TradeFixture) -> Result<()> {
    cleanup_trade_fixture(&fixture.plan, Duration::from_secs(30))?;
    loot_race::FixtureJournal {
        path: fixture.journal.clone(),
    }
    .complete()
}

// ─── Workflow ───────────────────────────────────────────────────────────────

fn trade_options(
    fixture: &TradeFixture,
    cli: &TradeSmokeCli,
    role: TradeRole,
    phase: TradeSmokePhase,
    sync: &Arc<TradeSmokeSync>,
) -> TradeSmokeOptions {
    let plan = &fixture.plan;
    let (me, partner) = match role {
        TradeRole::Initiator => (&plan.initiator, &plan.receiver),
        TradeRole::Receiver => (&plan.receiver, &plan.initiator),
    };
    TradeSmokeOptions {
        phase,
        role,
        character_guid: me.character_guid,
        partner_guid: partner.character_guid,
        item_guid: plan.item_guid,
        item_entry: plan.item_entry,
        item_slot: plan.item_slot,
        gold: plan.gold,
        expected: plan.expectation(),
        timeout_secs: cli.timeout_secs,
        sync: Arc::clone(sync),
    }
}

async fn verify_trade_db(fixture: &TradeFixture) -> Result<TradeDbState> {
    let expected = fixture.plan.expectation();
    let state = tokio::task::spawn_blocking(move || load_trade_db_state(&expected))
        .await
        .map_err(|error| anyhow!("trade DB worker join failed: {error}"))??;
    check_trade_db_state(&state, &fixture.plan.expectation())?;
    Ok(state)
}

fn fail_all(results: &mut [BotRunResult], failure: &str) {
    for result in results {
        result.trade.trade_smoke_passed = Some(false);
        if result.trade.trade_failure.is_none() {
            result.trade.trade_failure = Some(failure.to_string());
        }
    }
}

async fn run_trade_sessions(
    bots: &[config::BotConfig; 2],
    fixture: &TradeFixture,
    cli: &TradeSmokeCli,
    dungeon_id: u32,
    lfg_secs: u64,
    auto_teleport: bool,
    shutdown: &CancellationToken,
    deadline: tokio::time::Instant,
) -> (Vec<BotRunResult>, Option<String>) {
    let sync = Arc::new(TradeSmokeSync::new());
    let mut handles = tokio::task::JoinSet::new();
    for (index, role) in [TradeRole::Initiator, TradeRole::Receiver]
        .into_iter()
        .enumerate()
    {
        let bot = bots[index].clone();
        let options = trade_options(fixture, cli, role, TradeSmokePhase::Trade, &sync);
        let task_sync = Arc::clone(&sync);
        handles.spawn(async move {
            let run = run_bot_with_post_login_smoke(
                bot,
                dungeon_id,
                lfg_secs,
                auto_teleport,
                PostLoginSmokeOptions::Trade(options),
            )
            .await;
            match &run {
                Err(error) => task_sync.cancel(format!("{role:?} login failed: {error:#}")),
                Ok(result) if result.trade.trade_smoke_passed != Some(true) => {
                    task_sync.cancel(format!(
                        "{role:?} failed: {}",
                        result
                            .trade
                            .trade_failure
                            .as_deref()
                            .unwrap_or("unknown trade failure")
                    ))
                }
                Ok(_) => {}
            }
            run
        });
    }
    let mut results = Vec::with_capacity(2);
    let mut task_error = None;
    loop {
        let joined = tokio::select! {
            joined = handles.join_next() => joined,
            _ = shutdown.cancelled() => {
                sync.cancel("trade smoke received SIGINT/SIGTERM");
                handles.abort_all();
                while handles.join_next().await.is_some() {}
                task_error = Some("trade smoke received SIGINT/SIGTERM".to_string());
                break;
            }
            _ = tokio::time::sleep_until(deadline) => {
                sync.cancel("trade smoke exceeded its end-to-end deadline");
                handles.abort_all();
                while handles.join_next().await.is_some() {}
                task_error = Some(format!(
                    "trade smoke exceeded the {}s end-to-end deadline",
                    cli.workflow_deadline_secs
                ));
                break;
            }
        };
        let Some(joined) = joined else { break };
        match joined {
            Ok(Ok(result)) => results.push(result),
            Ok(Err(error)) => {
                task_error.get_or_insert(format!("{error:#}"));
            }
            Err(error) => {
                task_error.get_or_insert(format!("trade task join failed: {error}"));
            }
        }
    }
    results.sort_by_key(|result| result.account_id);
    (results, task_error)
}

async fn relog_and_verify(
    bots: &[config::BotConfig; 2],
    fixture: &TradeFixture,
    cli: &TradeSmokeCli,
    dungeon_id: u32,
    lfg_secs: u64,
    auto_teleport: bool,
    shutdown: &CancellationToken,
    deadline: tokio::time::Instant,
    results: &mut [BotRunResult],
) -> Result<()> {
    let sync = Arc::new(TradeSmokeSync::new());
    for (index, role) in [TradeRole::Initiator, TradeRole::Receiver]
        .into_iter()
        .enumerate()
    {
        let options = trade_options(fixture, cli, role, TradeSmokePhase::VerifyRelog, &sync);
        let relog = tokio::select! {
            _ = shutdown.cancelled() => bail!("trade relog cancelled by SIGINT/SIGTERM"),
            relog = tokio::time::timeout_at(deadline, run_bot_with_post_login_smoke(
                bots[index].clone(),
                dungeon_id,
                lfg_secs,
                auto_teleport,
                PostLoginSmokeOptions::Trade(options),
            )) => relog.map_err(|_| anyhow!("trade relog exceeded the end-to-end deadline"))??,
        };
        if !relog.trade.trade_relog_verified {
            bail!(
                "{role:?} relog did not complete a clean login/logout: {}",
                relog.trade.trade_failure.as_deref().unwrap_or("unknown")
            );
        }
        let result = results
            .iter_mut()
            .find(|result| result.account_id == bots[index].account_id)
            .context("relogged bot has no first-phase result")?;
        result.world_auth &= relog.world_auth;
        result.enum_characters &= relog.enum_characters;
        result.player_login_verified &= relog.player_login_verified;
        result.seen_opcodes.extend(relog.seen_opcodes);
        result.trade.trade_relog_verified = true;
    }
    verify_trade_db(fixture)
        .await
        .context("traded item/money did not survive a clean logout/relogin")?;
    for result in results.iter_mut() {
        result.trade.trade_db_verified_after_relog = true;
    }
    Ok(())
}

pub(crate) async fn run_trade_workflow(
    mut bots: Vec<config::BotConfig>,
    cli: TradeSmokeCli,
    dungeon_id: u32,
    lfg_secs: u64,
    auto_teleport: bool,
    shutdown: CancellationToken,
) -> Result<Vec<BotRunResult>> {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(cli.workflow_deadline_secs);
    bots.sort_by_key(|bot| !bot.account.eq_ignore_ascii_case(&cli.account_a));
    let bots: [config::BotConfig; 2] = bots
        .try_into()
        .map_err(|_| anyhow!("trade smoke requires exactly two bots"))?;
    if !bots[0].account.eq_ignore_ascii_case(&cli.account_a)
        || !bots[1].account.eq_ignore_ascii_case(&cli.account_b)
    {
        bail!("trade bots do not match --trade-account-a/--trade-account-b");
    }
    if shutdown.is_cancelled() {
        bail!("trade smoke cancelled before fixture setup");
    }
    let journal = validate_trade_journal_contract()?;
    let fixture = {
        let bots = bots.clone();
        let cli = cli.clone();
        tokio::task::spawn_blocking(move || prepare_trade_fixture(&bots, &cli, journal))
            .await
            .map_err(|error| anyhow!("trade fixture DB worker join failed: {error}"))??
    };

    let (mut results, task_error) = run_trade_sessions(
        &bots,
        &fixture,
        &cli,
        dungeon_id,
        lfg_secs,
        auto_teleport,
        &shutdown,
        deadline,
    )
    .await;
    if let Some(error) = &task_error {
        fail_all(&mut results, error);
    }

    let wire_passed = task_error.is_none()
        && results.len() == 2
        && results
            .iter()
            .all(|result| result.trade.trade_smoke_passed == Some(true));
    if wire_passed {
        match verify_trade_db(&fixture).await {
            Ok(state) => {
                for result in &mut results {
                    result.trade.trade_db_verified_after_logout = true;
                    result.trade.trade_money_after = Some(
                        if result.character_guid == fixture.plan.initiator.character_guid {
                            state.initiator_money
                        } else {
                            state.receiver_money
                        },
                    );
                }
                if let Err(error) = relog_and_verify(
                    &bots,
                    &fixture,
                    &cli,
                    dungeon_id,
                    lfg_secs,
                    auto_teleport,
                    &shutdown,
                    deadline,
                    &mut results,
                )
                .await
                {
                    fail_all(&mut results, &format!("{error:#}"));
                }
            }
            Err(error) => fail_all(
                &mut results,
                &format!("trade not persisted after logout: {error:#}"),
            ),
        }
    }

    let cleanup = {
        let fixture = fixture.clone();
        tokio::task::spawn_blocking(move || cleanup_and_complete(&fixture))
            .await
            .map_err(|error| anyhow!("trade cleanup DB worker join failed: {error}"))?
    };
    if let Err(error) = cleanup {
        bail!("trade fixture restore failed: {error:#}");
    }
    if results.len() != 2 {
        bail!(
            "trade smoke produced {} results instead of 2{}",
            results.len(),
            task_error
                .as_deref()
                .map(|error| format!(": {error}"))
                .unwrap_or_default()
        );
    }
    Ok(results)
}
