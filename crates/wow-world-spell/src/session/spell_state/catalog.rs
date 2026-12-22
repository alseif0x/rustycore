impl crate::SessionSpellState {
    pub fn restore_represented_character_spell_charge_like_cpp(
        &mut self,
        hub: &mut wow_world_core::session::HubMut<'_>,
        category_id: u32,
    ) -> bool {
        self.restore_represented_character_spell_charge_with_snapshot_like_cpp(hub, category_id)
            .is_some()
    }

    /// Restore one consumed charge from the session's represented charge ledger and
    /// return `(consumed_charges, next_recovery_time_ms)` for `SMSG_SET_SPELL_CHARGES`.
    pub fn restore_represented_character_spell_charge_with_snapshot_like_cpp(
        &mut self,
        hub: &mut wow_world_core::session::HubMut<'_>,
        category_id: u32,
    ) -> Option<(u8, u32)> {
        self.mutate_player_spell_history_like_cpp(hub, |history| {
            if !history.charges_loaded {
                return None;
            }
            let charges = history.charges.get_mut(&category_id)?;
            charges.pop_back()?;
            let now_ms = charges
                .front()
                .map_or(0, |front| charge_clock_now_ms_like_cpp(front.recharge_end_ms));
            let snapshot = history.charge_packet_snapshot_like_cpp(category_id, now_ms);
            if history
                .charges
                .get(&category_id)
                .is_some_and(std::collections::VecDeque::is_empty)
            {
                history.charges.remove(&category_id);
            }
            Some(snapshot)
        })
        .flatten()
    }
}

pub(crate) fn charge_clock_now_ms_like_cpp(reference_end_ms: u64) -> u64 {
    const UNIX_MS_THRESHOLD: u64 = 1_000_000_000_000;
    if reference_end_ms >= UNIX_MS_THRESHOLD {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis().min(u128::from(u64::MAX)) as u64)
    } else {
        u64::from(wow_world_core::session::game_time_ms_like_cpp())
    }
}
