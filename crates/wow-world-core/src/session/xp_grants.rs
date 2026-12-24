// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

use wow_entities::Player;

impl crate::session::HubMut<'_> {
    /// Mirror C++ update-field side effects from `SetXP` / `GiveLevel` until
    /// canonical map-owned `SendObjectUpdates` has complete session fanout.
    pub fn sync_represented_xp_level_to_canonical_and_client_like_cpp(
        &mut self,
        level_changed: bool,
        rest_info_mask: u8,
    ) {
        if self.core.player_guid().is_none() {
            return;
        }

        let level = self.shared().player_level_like_cpp();
        let (Some(xp), Some(next_level_xp), Some(scaling_player_level_delta)) = (
            self.shared().resolved_player_xp_like_cpp(),
            self.shared().resolved_player_next_level_xp_like_cpp(),
            self.shared().resolved_player_scaling_level_delta_like_cpp(),
        ) else {
            return;
        };
        let xp = xp.min(i32::MAX as u32) as i32;
        let next_level_xp = next_level_xp.min(i32::MAX as u32) as i32;
        // `GiveLevel` may publish and clear its stat delta before C++'s final
        // `SetXP(newXP)`. Preserve that final unconditional ModifyValue mark
        // without writing a second progression value back into the owner.
        let owner_marked = self
            .core
            .with_owned_player_mut_like_cpp(|player| {
                player.mark_xp_changed_like_cpp();
                player.mark_scaling_player_level_delta_changed_like_cpp();
            })
            .is_some();
        #[cfg(not(any(test, feature = "test-fixtures")))]
        if !owner_marked {
            return;
        }
        #[cfg(any(test, feature = "test-fixtures"))]
        if !owner_marked && self.core.player_handle_like_cpp.is_some() {
            // A stale handle is an unknown owner in tests too. Only legacy
            // handle-less fixtures may exercise the isolated packet adapter.
            return;
        }

        // C++ mutates RestInfo and XP on the same Player update mask before
        // `Map::SendObjectUpdates`. Build one isolated transitional delta so
        // the explicit session fanout neither splits nor duplicates RestInfo,
        // and does not leak unrelated canonical dirty fields.
        let mut delta = Player::new(None, false);
        delta.clear_data_changes();
        if level_changed {
            delta.unit_mut().set_level(level);
            delta.set_next_level_xp(next_level_xp);
        }
        delta.set_xp(xp);
        delta.mark_xp_changed_like_cpp();
        delta.set_scaling_player_level_delta_like_cpp(scaling_player_level_delta);
        delta.mark_scaling_player_level_delta_changed_like_cpp();
        if rest_info_mask != 0 {
            let (Some(rest_threshold), Some(rest_state)) = (
                self.shared().resolved_xp_rest_threshold_like_cpp(),
                self.shared().resolved_xp_rest_state_like_cpp(),
            ) else {
                return;
            };
            delta.prepare_rest_info_values_update_like_cpp(
                0,
                rest_threshold,
                rest_state,
                rest_info_mask,
            );
        }
        let update = delta.values_update(true);
        self.core.send_player_values_update_like_cpp(&update);

        // C++ `Player::GiveLevel` (`Player.cpp:2531-2533`): keep active Hunter/Summon
        // pet synchronized when the owner levels up.
        if level_changed
            && let Some(pet_guid) = self.shared().represented_pet_guid_like_cpp()
        {
            let map_id = self.core.player_map_id_like_cpp();
            let owner_level_xp = self.shared().resolved_player_xp_for_level_like_cpp(level);
            let xp_for_level = |lvl: u8| {
                (lvl == level)
                    .then_some(owner_level_xp)
                    .flatten()
                    .unwrap_or_else(|| u32::from(lvl.max(1)).saturating_mul(400))
            };
            let pet_update = self.core.with_canonical_pet_mut_like_cpp(pet_guid, |pet| {
                let outcome = pet.synchronize_level_with_owner_like_cpp(level, xp_for_level)?;
                if !outcome.changed {
                    return None;
                }
                let lvl_u32 = u32::from(level.max(1));
                let min_dmg = (lvl_u32.saturating_sub(lvl_u32 / 4)).max(1);
                let max_dmg = (lvl_u32.saturating_add(lvl_u32 / 4)).max(min_dmg);
                let creature = pet.creature_mut();
                creature.ai_ownership_mut().min_damage = min_dmg;
                creature.ai_ownership_mut().max_damage = max_dmg;
                let max_hp = creature.max_health().max(u64::from(30 + 60 * lvl_u32));
                creature.unit_mut().set_max_health(max_hp);
                creature.unit_mut().set_health(max_hp);
                Some(creature.unit().values_update())
            });
            if let Some(Some(unit_update)) = pet_update
                && let Some(pkt) = crate::entity_update_bridge::unit_values_update_to_update_object(
                    pet_guid,
                    map_id,
                    &unit_update,
                )
            {
                self.core.send_packet(&pkt);
            }
        }
    }
}
