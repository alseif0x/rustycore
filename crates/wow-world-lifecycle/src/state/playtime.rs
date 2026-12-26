use super::SessionLifecycleState;
use std::time::Instant;

impl SessionLifecycleState {
    pub fn total_played_time_like_cpp(&self) -> u32 {
        self.total_played_time
    }

    pub fn set_total_played_time_like_cpp(&mut self, total_played_time: u32) {
        self.total_played_time = total_played_time;
    }

    pub fn level_played_time_like_cpp(&self) -> u32 {
        self.level_played_time
    }

    pub fn set_level_played_time_like_cpp(&mut self, level_played_time: u32) {
        self.level_played_time = level_played_time;
    }

    pub fn login_time_like_cpp(&self) -> Option<Instant> {
        self.login_time
    }

    pub fn set_login_time_like_cpp(&mut self, login_time: Option<Instant>) {
        self.login_time = login_time;
    }

    pub fn current_played_time_values_like_cpp(&self) -> (u32, u32) {
        let session_secs: u32 = self
            .login_time_like_cpp()
            .map(|time| time.elapsed().as_secs() as u32)
            .unwrap_or(0);
        (
            self.total_played_time_like_cpp()
                .saturating_add(session_secs),
            self.level_played_time_like_cpp()
                .saturating_add(session_secs),
        )
    }

    /// C++ `Player::Update` (`Player.cpp:1072-1078`): advance both total and
    /// current-level played time counters by `delta_secs`.
    pub fn advance_online_played_time_secs_like_cpp(&mut self, delta_secs: u32) {
        self.total_played_time = self.total_played_time.saturating_add(delta_secs);
        self.level_played_time = self.level_played_time.saturating_add(delta_secs);
    }
}

#[cfg(test)]
mod tests {
    use super::SessionLifecycleState;

    #[test]
    fn advance_online_played_time_increments_both_counters_and_saturates() {
        let mut state = SessionLifecycleState::new_like_cpp();
        state.set_total_played_time_like_cpp(100);
        state.set_level_played_time_like_cpp(25);

        state.advance_online_played_time_secs_like_cpp(0);
        assert_eq!(state.total_played_time_like_cpp(), 100);
        assert_eq!(state.level_played_time_like_cpp(), 25);

        state.advance_online_played_time_secs_like_cpp(15);
        assert_eq!(state.total_played_time_like_cpp(), 115);
        assert_eq!(state.level_played_time_like_cpp(), 40);

        state.set_total_played_time_like_cpp(u32::MAX - 2);
        state.advance_online_played_time_secs_like_cpp(5);
        assert_eq!(state.total_played_time_like_cpp(), u32::MAX);
        assert_eq!(state.level_played_time_like_cpp(), 45);
    }
}
