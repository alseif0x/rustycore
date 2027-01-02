use super::*;

pub(crate) const SHUTDOWN_EXIT_CODE_LIKE_CPP: i32 = 0;
pub(crate) const ERROR_EXIT_CODE_LIKE_CPP: i32 = 1;
#[cfg(test)]
pub(crate) const RESTART_EXIT_CODE_LIKE_CPP: i32 = 2;
pub(crate) const WORLD_SESSION_SHUTDOWN_FLUSH_TIMEOUT_LIKE_CPP: Duration = Duration::from_secs(2);
pub(crate) const WORLD_SESSION_SHUTDOWN_DRAIN_TIMEOUT_LIKE_CPP: Duration = Duration::from_secs(5);
pub(crate) const WORLD_SESSION_FINALIZE_STEP_TIMEOUT_LIKE_CPP: Duration = Duration::from_secs(15);
pub(crate) const WORLD_SESSION_FORCE_CANCEL_TIMEOUT_LIKE_CPP: Duration = Duration::from_secs(20);
pub(crate) const REALM_TYPE_NORMAL_LIKE_CPP: u8 = 0;
pub(crate) const REALM_TYPE_PVP_LIKE_CPP: u8 = 1;
pub(crate) const REALM_TYPE_RPPVP_LIKE_CPP: u8 = 8;
pub(crate) const MAX_CLIENT_REALM_TYPE_LIKE_CPP: u8 = 14;
pub(crate) const REALM_TYPE_FFA_PVP_LIKE_CPP: u8 = 16;
pub(crate) const SEC_ADMINISTRATOR_LIKE_CPP: u8 = 3;

#[derive(Debug)]
pub(crate) struct WorldRuntimeStateLikeCpp {
    pub(crate) stop_event: AtomicBool,
    pub(crate) exit_code: AtomicI32,
    pub(crate) stop_notify: Notify,
    #[allow(dead_code)]
    pub(crate) world_loop_counter: AtomicU32,
}

impl WorldRuntimeStateLikeCpp {
    pub(crate) fn new() -> Self {
        Self {
            stop_event: AtomicBool::new(false),
            exit_code: AtomicI32::new(SHUTDOWN_EXIT_CODE_LIKE_CPP),
            stop_notify: Notify::new(),
            world_loop_counter: AtomicU32::new(0),
        }
    }

    pub(crate) fn is_stopped_like_cpp(&self) -> bool {
        self.stop_event.load(Ordering::Acquire)
    }

    pub(crate) fn stop_now_like_cpp(&self, exit_code: i32) {
        self.exit_code.store(exit_code, Ordering::Release);
        self.stop_event.store(true, Ordering::Release);
        self.stop_notify.notify_waiters();
    }

    pub(crate) async fn wait_until_stopped_like_cpp(&self) {
        loop {
            let notified = self.stop_notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if self.is_stopped_like_cpp() {
                return;
            }
            notified.await;
        }
    }

    pub(crate) fn get_exit_code_like_cpp(&self) -> i32 {
        self.exit_code.load(Ordering::Acquire)
    }

    #[cfg(test)]
    pub(crate) fn increment_world_loop_counter_like_cpp(&self) -> u32 {
        self.world_loop_counter.fetch_add(1, Ordering::AcqRel) + 1
    }

    #[cfg(test)]
    pub(crate) fn world_loop_counter_like_cpp(&self) -> u32 {
        self.world_loop_counter.load(Ordering::Acquire)
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct RealmHandleLikeCpp {
    pub(crate) region: u8,
    pub(crate) site: u8,
    pub(crate) realm: u32,
}

impl RealmHandleLikeCpp {
    pub(crate) fn new_like_cpp(region: u8, site: u8, realm: u32) -> Self {
        Self {
            region,
            site,
            realm,
        }
    }

    pub(crate) fn address_like_cpp(self) -> u32 {
        (u32::from(self.region) << 24) | (u32::from(self.site) << 16) | (self.realm & 0xFFFF)
    }

    #[cfg(test)]
    pub(crate) fn address_string_like_cpp(self) -> String {
        format!("{}-{}-{}", self.region, self.site, self.realm)
    }

    pub(crate) fn sub_region_address_like_cpp(self) -> String {
        format!("{}-{}-0", self.region, self.site)
    }
}

impl PartialEq for RealmHandleLikeCpp {
    fn eq(&self, other: &Self) -> bool {
        self.realm == other.realm
    }
}

impl Eq for RealmHandleLikeCpp {}

impl PartialOrd for RealmHandleLikeCpp {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for RealmHandleLikeCpp {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.realm.cmp(&other.realm)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RealmListEntryLikeCpp {
    pub(crate) id: RealmHandleLikeCpp,
    pub(crate) build: u32,
    pub(crate) name: String,
    pub(crate) normalized_name: String,
    pub(crate) address: String,
    pub(crate) local_address: String,
    pub(crate) port: u16,
    pub(crate) icon: u8,
    pub(crate) flag: u8,
    pub(crate) timezone: u8,
    pub(crate) allowed_security_level: u8,
    pub(crate) population: f32,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct RealmListSnapshotLikeCpp {
    pub(crate) realms: BTreeMap<RealmHandleLikeCpp, RealmListEntryLikeCpp>,
    pub(crate) sub_regions: BTreeSet<String>,
}

impl RealmListSnapshotLikeCpp {
    pub(crate) fn replace_like_cpp(&mut self, next: Self) -> RealmListRefreshSummaryLikeCpp {
        let added = next
            .realms
            .keys()
            .filter(|h| !self.realms.contains_key(h))
            .count();
        let updated = next.realms.len() - added;
        let removed = self
            .realms
            .keys()
            .filter(|h| !next.realms.contains_key(h))
            .count();
        let (realms, sub_regions) = (next.realms.len(), next.sub_regions.len());
        *self = next;
        RealmListRefreshSummaryLikeCpp {
            realms,
            sub_regions,
            added,
            updated,
            removed,
        }
    }

    #[cfg(test)]
    pub(crate) fn get_realm_like_cpp(
        &self,
        handle: RealmHandleLikeCpp,
    ) -> Option<&RealmListEntryLikeCpp> {
        self.realms.get(&handle)
    }

    pub(crate) fn get_realm_by_id_like_cpp(&self, realm_id: u32) -> Option<&RealmListEntryLikeCpp> {
        self.realms
            .get(&RealmHandleLikeCpp::new_like_cpp(0, 0, realm_id))
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct RealmListRefreshSummaryLikeCpp {
    pub(crate) realms: usize,
    pub(crate) sub_regions: usize,
    pub(crate) added: usize,
    pub(crate) updated: usize,
    pub(crate) removed: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RealmListRawRowLikeCpp {
    pub(crate) realm_id: u32,
    pub(crate) name: String,
    pub(crate) address: String,
    pub(crate) local_address: String,
    pub(crate) port: u16,
    pub(crate) icon: u8,
    pub(crate) flag: u8,
    pub(crate) timezone: u8,
    pub(crate) allowed_security_level: u8,
    pub(crate) population: f32,
    pub(crate) build: u32,
    pub(crate) region: u8,
    pub(crate) battlegroup: u8,
}

pub(crate) fn process_exit_code_like_cpp(exit_code: i32) -> ExitCode {
    let exit_code = u8::try_from(exit_code).unwrap_or(1);
    ExitCode::from(exit_code)
}

#[derive(Debug, Default)]
pub(crate) struct ActiveWorldSessionCancellationLikeCpp {
    pub(crate) cancelled: AtomicBool,
    pub(crate) notify: Notify,
}

impl ActiveWorldSessionCancellationLikeCpp {
    pub(crate) fn cancel_like_cpp(&self) {
        self.cancelled.store(true, Ordering::Release);
        // One cancellation waiter exists per session; `notify_one` stores a
        // permit when the waiter has not been polled yet, avoiding a lost wake.
        self.notify.notify_one();
    }

    pub(crate) async fn cancelled_like_cpp(&self) {
        loop {
            let notified = self.notify.notified();
            if self.cancelled.load(Ordering::Acquire) {
                return;
            }
            notified.await;
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct ActiveWorldSessionLikeCpp {
    pub(crate) account_id: u32,
    pub(crate) command_tx: flume::Sender<SessionCommand>,
    /// The session's phase rail (#787). Registration alone does not mean the
    /// session is consuming it: `ready_for_phases_like_cpp` is set by the task
    /// that owns the session once it actually parks on the rail, so the
    /// producer never counts a session that cannot answer.
    pub(crate) phase_tx: flume::Sender<wow_world::session::mailbox::SessionPhaseRequestLikeCpp>,
    pub(crate) ready_for_phases_like_cpp: Arc<AtomicBool>,
    pub(crate) cancellation: Arc<ActiveWorldSessionCancellationLikeCpp>,
}

#[derive(Debug)]
pub(crate) struct ActiveWorldSessionRegistrationGuardLikeCpp {
    pub(crate) registry: Arc<ActiveWorldSessionRegistryLikeCpp>,
    pub(crate) id: u64,
}

impl Drop for ActiveWorldSessionRegistrationGuardLikeCpp {
    fn drop(&mut self) {
        self.registry.unregister(self.id);
    }
}

/// Minimal Rust equivalent of C++ `World::m_sessions`.
///
/// C++ `World::KickAll` / `World::UpdateSessions` operate on all active
/// `WorldSession` objects, including authenticated sessions still on the
/// character screen. `PlayerRegistry` is not enough because it only contains
/// sessions with a logged-in player. This registry intentionally stores only
/// the command rail needed by world-owned operations; the session task remains
/// the sole owner of `WorldSession` mutation.
#[derive(Debug)]
pub(crate) struct ActiveWorldSessionRegistryLikeCpp {
    pub(crate) next_id: AtomicU64,
    pub(crate) sessions: Mutex<BTreeMap<u64, ActiveWorldSessionLikeCpp>>,
    pub(crate) quarantined_accounts: Mutex<BTreeSet<u32>>,
    pub(crate) accepting_sessions: AtomicBool,
    pub(crate) stop_sessions: AtomicBool,
}

impl Default for ActiveWorldSessionRegistryLikeCpp {
    fn default() -> Self {
        Self {
            next_id: AtomicU64::new(0),
            sessions: Mutex::new(BTreeMap::new()),
            quarantined_accounts: Mutex::new(BTreeSet::new()),
            accepting_sessions: AtomicBool::new(true),
            stop_sessions: AtomicBool::new(false),
        }
    }
}

impl ActiveWorldSessionRegistryLikeCpp {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn quarantine_account_like_cpp(&self, account_id: u32) {
        self.quarantined_accounts
            .lock()
            .expect("quarantined accounts lock poisoned")
            .insert(account_id);
    }

    pub(crate) fn try_register(
        &self,
        account_id: u32,
        command_tx: flume::Sender<SessionCommand>,
        phase_tx: flume::Sender<wow_world::session::mailbox::SessionPhaseRequestLikeCpp>,
    ) -> Option<(
        u64,
        Arc<ActiveWorldSessionCancellationLikeCpp>,
        Arc<AtomicBool>,
    )> {
        let mut sessions = self
            .sessions
            .lock()
            .expect("active world session registry lock poisoned");
        if !self.accepting_sessions.load(Ordering::Acquire)
            || self
                .quarantined_accounts
                .lock()
                .expect("quarantined accounts lock poisoned")
                .contains(&account_id)
        {
            return None;
        }
        let id = self
            .next_id
            .fetch_add(1, Ordering::Relaxed)
            .saturating_add(1);
        let cancellation = Arc::new(ActiveWorldSessionCancellationLikeCpp::default());
        let ready_for_phases_like_cpp = Arc::new(AtomicBool::new(false));
        sessions.insert(
            id,
            ActiveWorldSessionLikeCpp {
                account_id,
                command_tx,
                phase_tx,
                ready_for_phases_like_cpp: Arc::clone(&ready_for_phases_like_cpp),
                cancellation: Arc::clone(&cancellation),
            },
        );
        Some((id, cancellation, ready_for_phases_like_cpp))
    }

    /// The sessions C++ `World::UpdateSessions` would drive this step: every
    /// registered session that is actually consuming its phase rail, including
    /// those still on the character screen (`World.cpp:3394-3420`).
    pub(crate) fn world_phase_participants_like_cpp(
        &self,
    ) -> Vec<flume::Sender<wow_world::session::mailbox::SessionPhaseRequestLikeCpp>> {
        let sessions = self
            .sessions
            .lock()
            .expect("active world session registry lock poisoned");
        sessions
            .values()
            .filter(|session| session.ready_for_phases_like_cpp.load(Ordering::Acquire))
            .map(|session| session.phase_tx.clone())
            .collect()
    }

    #[cfg(test)]
    pub(crate) fn register(
        &self,
        account_id: u32,
        command_tx: flume::Sender<SessionCommand>,
    ) -> u64 {
        let (phase_tx, _phase_rx) = flume::bounded(2);
        self.try_register(account_id, command_tx, phase_tx)
            .expect("test registry must still accept sessions")
            .0
    }

    pub(crate) fn begin_shutdown_like_cpp(&self) {
        // Serialize with `try_register`: when this method returns, every
        // registration that won the race is already visible in `sessions`,
        // and every later registration is rejected.
        let _sessions = self
            .sessions
            .lock()
            .expect("active world session registry lock poisoned");
        self.accepting_sessions.store(false, Ordering::Release);
    }

    pub(crate) fn is_shutting_down_like_cpp(&self) -> bool {
        !self.accepting_sessions.load(Ordering::Acquire)
    }

    pub(crate) fn request_session_stop_like_cpp(&self) {
        self.stop_sessions.store(true, Ordering::Release);
    }

    pub(crate) fn should_stop_sessions_like_cpp(&self) -> bool {
        self.stop_sessions.load(Ordering::Acquire)
    }

    pub(crate) fn cancel_all_sessions_like_cpp(&self) -> usize {
        debug_assert!(self.is_shutting_down_like_cpp());
        let sessions = self.snapshot_like_cpp();
        for (_, session) in &sessions {
            session.cancellation.cancel_like_cpp();
        }
        sessions.len()
    }

    pub(crate) fn unregister(&self, id: u64) -> Option<ActiveWorldSessionLikeCpp> {
        let mut sessions = self
            .sessions
            .lock()
            .expect("active world session registry lock poisoned");
        sessions.remove(&id)
    }

    pub(crate) fn snapshot_like_cpp(&self) -> Vec<(u64, ActiveWorldSessionLikeCpp)> {
        let sessions = self
            .sessions
            .lock()
            .expect("active world session registry lock poisoned");
        sessions
            .iter()
            .map(|(id, session)| (*id, session.clone()))
            .collect()
    }

    pub(crate) fn len_like_cpp(&self) -> usize {
        self.sessions
            .lock()
            .expect("active world session registry lock poisoned")
            .len()
    }

    pub(crate) fn is_empty_like_cpp(&self) -> bool {
        self.len_like_cpp() == 0
    }

    pub(crate) async fn wait_until_empty_like_cpp(&self, wait_timeout: Duration) -> bool {
        tokio::time::timeout(wait_timeout, async {
            while !self.is_empty_like_cpp() {
                // Polling avoids losing a `notify_waiters` wake between an
                // empty check and creation of a `Notified` future.
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .is_ok()
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.len_like_cpp()
    }
}

#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FreezeDetectorPollOutcomeLikeCpp {
    Advanced,
    StillAlive,
    Abort { stuck_ms: u32 },
}

#[cfg(test)]
#[derive(Debug)]
pub(crate) struct FreezeDetectorLikeCpp {
    pub(crate) world_loop_counter: u32,
    pub(crate) last_change_ms_time: u32,
    pub(crate) max_core_stuck_time_in_ms: u32,
}

#[cfg(test)]
impl FreezeDetectorLikeCpp {
    pub(crate) fn new(max_core_stuck_time_in_ms: u32, start_ms_time: u32) -> Self {
        Self {
            world_loop_counter: 0,
            last_change_ms_time: start_ms_time,
            max_core_stuck_time_in_ms,
        }
    }

    pub(crate) fn poll_once_like_cpp(
        &mut self,
        current_ms_time: u32,
        world_loop_counter: u32,
    ) -> FreezeDetectorPollOutcomeLikeCpp {
        if self.world_loop_counter != world_loop_counter {
            self.last_change_ms_time = current_ms_time;
            self.world_loop_counter = world_loop_counter;
            return FreezeDetectorPollOutcomeLikeCpp::Advanced;
        }

        let ms_time_diff = current_ms_time.wrapping_sub(self.last_change_ms_time);
        if ms_time_diff > self.max_core_stuck_time_in_ms {
            FreezeDetectorPollOutcomeLikeCpp::Abort {
                stuck_ms: ms_time_diff,
            }
        } else {
            FreezeDetectorPollOutcomeLikeCpp::StillAlive
        }
    }
}

#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WorldUpdateLoopStepOutcomeLikeCpp {
    Sleep {
        sleep_ms: u32,
        log_waiting_like_cpp: bool,
    },
    Update {
        diff_ms: u32,
        next_real_prev_time_ms: u32,
    },
}

#[cfg(test)]
pub(crate) fn half_max_core_stuck_time_like_cpp(max_core_stuck_time_ms: u32) -> u32 {
    let half = max_core_stuck_time_ms / 2;
    if half == 0 { u32::MAX } else { half }
}

#[cfg(test)]
pub(crate) fn world_update_loop_step_like_cpp(
    world: &WorldRuntimeStateLikeCpp,
    real_prev_time_ms: u32,
    real_curr_time_ms: u32,
    min_update_diff_ms: u32,
    max_core_stuck_time_ms: u32,
) -> WorldUpdateLoopStepOutcomeLikeCpp {
    world.increment_world_loop_counter_like_cpp();

    let diff_ms = real_curr_time_ms.wrapping_sub(real_prev_time_ms);
    if diff_ms < min_update_diff_ms {
        let sleep_ms = min_update_diff_ms - diff_ms;
        return WorldUpdateLoopStepOutcomeLikeCpp::Sleep {
            sleep_ms,
            log_waiting_like_cpp: sleep_ms
                >= half_max_core_stuck_time_like_cpp(max_core_stuck_time_ms),
        };
    }

    WorldUpdateLoopStepOutcomeLikeCpp::Update {
        diff_ms,
        next_real_prev_time_ms: real_curr_time_ms,
    }
}
