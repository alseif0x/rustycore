use crate::records::RepresentedSpellFocusObjectLikeCpp;
use wow_world_core::session::spell_has_no_unrepresented_runtime_hooks_from_authority_like_cpp;
impl crate::SessionSpellState {
    pub fn search_spell_focus_like_cpp(
        &self,
        hub: wow_world_core::session::HubRef<'_>,
        focus_id: u32,
    ) -> Option<RepresentedSpellFocusObjectLikeCpp> {
        if focus_id == 0 {
            return None;
        }
        let caster_position = hub.player_position_like_cpp()?;
        let player_map_key = hub.core.current_canonical_player_map_key_like_cpp()?;
        let manager = hub.core.canonical_map_manager.as_ref()?;
        let Ok(manager) = manager.lock() else {
            return None;
        };
        let (caster_combat_reach, caster_phase_shift) = hub
            .core
            .player_handle_like_cpp
            .and_then(|handle| {
                manager.with_player_like_cpp(handle, |player| {
                    (
                        player.unit().data().combat_reach.max(0.0),
                        player.unit().world().phase_shift().clone(),
                    )
                })
            })
            .unwrap_or_else(|| (0.0, wow_entities::PhaseShift::default()));
        let managed = manager.find_map(player_map_key.map_id, player_map_key.instance_id)?;
        let map = managed.map();
        let nearby = map.nearby_cell_guids_like_cpp(
            caster_position.x,
            caster_position.y,
            map.visibility_range(),
        );
        for guid in nearby.grid.gameobjects {
            let Some(gameobject) = map.get_typed_game_object(guid) else {
                continue;
            };
            let world = gameobject.world();
            // C++ `GameObjectFocusCheck` (`GridNotifiers.h:703-710`, `GridNotifiersImpl.h:208-226`):
            // requires matching `GetSpellFocusType()`, `isSpawned()`, `InSamePhase`, and `IsWithinDist`.
            if !world.object().is_in_world()
                || !gameobject.is_spawned_like_cpp()
                || !caster_phase_shift.can_see(world.phase_shift())
            {
                continue;
            }
            let Some(source) = gameobject.represented_spell_focus_use_source_like_cpp() else {
                continue;
            };
            if source.focus_type != focus_id {
                continue;
            }
            let max_dist = source.radius as f32 + world.combat_reach() + caster_combat_reach;
            if !world.position().is_within_dist(&caster_position, max_dist) {
                continue;
            }
            return Some(RepresentedSpellFocusObjectLikeCpp {
                guid,
                map_key: player_map_key,
                position: world.position(),
                source,
            });
        }
        None
    }
    pub fn reset_represented_character_spell_charges_like_cpp(
        &mut self,
        hub: &mut wow_world_core::session::HubMut<'_>,
    ) {
        let _ = self.mutate_player_spell_history_like_cpp(hub, |history| {
            history.charges.clear();
            history.charges_loaded = false;
        });
    }
    pub fn mark_represented_character_spell_charges_loaded_like_cpp(
        &mut self,
        hub: &mut wow_world_core::session::HubMut<'_>,
    ) {
        let _ = self.mutate_player_spell_history_like_cpp(hub, |history| {
            history.charges_loaded = true;
        });
    }
    pub fn record_loaded_character_spell_charge_like_cpp(
        &mut self,
        hub: &mut wow_world_core::session::HubMut<'_>,
        category_id: u32,
        recharge_start_unix_secs: i64,
        recharge_end_unix_secs: i64,
    ) {
        let _ = self.mutate_player_spell_history_like_cpp(hub, |history| {
            history.charges.entry(category_id).or_default().push_back(
                wow_entities::SpellChargeState {
                    recharge_start_ms: u64::try_from(recharge_start_unix_secs)
                        .unwrap_or(0)
                        .saturating_mul(1_000),
                    recharge_end_ms: u64::try_from(recharge_end_unix_secs)
                        .unwrap_or(0)
                        .saturating_mul(1_000),
                },
            );
        });
    }
    /// Prove that applying/casting one spell cannot enter an unrepresented
    /// C++ spell script, legacy spell script, or linked-spell hook.
    ///
    /// Rank indeterminacy is not treated as absence: a negative
    /// `spell_script_names` binding can cover the whole C++ chain.
    pub fn spell_has_no_unrepresented_runtime_hooks_like_cpp(
        &self,
        hub: wow_world_core::session::HubRef<'_>,
        spell_id: u32,
    ) -> bool {
        let result = spell_has_no_unrepresented_runtime_hooks_from_authority_like_cpp(
            spell_id,
            self.spell_script_exact_spell_ids_like_cpp.as_deref(),
            self.spell_script_all_rank_root_spell_ids_like_cpp
                .as_deref(),
            self.legacy_spell_script_spell_ids_like_cpp.as_deref(),
            self.spell_linked_rejected_trigger_spell_ids_like_cpp
                .as_deref(),
            hub.catalogs.spell_catalogs.spell_chain_store.as_deref(),
            hub.catalogs.spell_catalogs.spell_linked_store.as_deref(),
        );
        if spell_id == 8690 && std::env::var_os("RUSTYCORE_DEATH_TIMER_TRACE").is_some() {
            let exact = self.spell_script_exact_spell_ids_like_cpp.as_deref();
            let all_rank_root = self
                .spell_script_all_rank_root_spell_ids_like_cpp
                .as_deref();
            let legacy = self.legacy_spell_script_spell_ids_like_cpp.as_deref();
            let rejected_linked = self
                .spell_linked_rejected_trigger_spell_ids_like_cpp
                .as_deref();
            let chains = hub.catalogs.spell_catalogs.spell_chain_store.as_deref();
            let linked = hub.catalogs.spell_catalogs.spell_linked_store.as_deref();
            let first_rank = chains.map(|chains| chains.first_spell_in_chain_like_cpp(spell_id));
            let chain_diagnostics = chains
                .and_then(|chains| chains.indeterminate_diagnostics_for_spell_like_cpp(spell_id));
            tracing::info!(
                spell_id,
                result,
                exact_source_present = exact.is_some(),
                exact_contains_8690 = exact.is_some_and(|ids| ids.contains(&spell_id)),
                first_rank,
                all_rank_root_source_present = all_rank_root.is_some(),
                all_rank_root_contains_first_rank = all_rank_root.is_some_and(|ids| {
                    first_rank.is_some_and(|first_rank| ids.contains(&first_rank))
                }),
                legacy_source_present = legacy.is_some(),
                legacy_contains_8690 = legacy.is_some_and(|ids| ids.contains(&spell_id)),
                rejected_linked_source_present = rejected_linked.is_some(),
                rejected_linked_contains_8690 =
                    rejected_linked.is_some_and(|ids| ids.contains(&spell_id)),
                chain_store_present = chains.is_some(),
                chain_diagnostics_present = chain_diagnostics.is_some(),
                chain_diagnostics_len = chain_diagnostics.map(|diagnostics| diagnostics.len()),
                linked_store_present = linked.is_some(),
                linked_cast_present = linked.is_some_and(|linked| {
                    linked
                        .get_spell_linked_like_cpp(wow_data::SpellLinkedTypeLikeCpp::Cast, spell_id)
                        .is_some()
                }),
                linked_hit_present = linked.is_some_and(|linked| {
                    linked
                        .get_spell_linked_like_cpp(wow_data::SpellLinkedTypeLikeCpp::Hit, spell_id)
                        .is_some()
                }),
                linked_aura_present = linked.is_some_and(|linked| {
                    linked
                        .get_spell_linked_like_cpp(wow_data::SpellLinkedTypeLikeCpp::Aura, spell_id)
                        .is_some()
                }),
                linked_remove_present = linked.is_some_and(|linked| {
                    linked
                        .get_spell_linked_like_cpp(
                            wow_data::SpellLinkedTypeLikeCpp::Remove,
                            spell_id,
                        )
                        .is_some()
                }),
                "RUST_STUCK runtime_hook_authority"
            );
        }
        result
    }
    /// Prove that every effective effect and every world-table hook for one
    /// source spell is inert for the bounded rear physical/melee hit profile.
    pub fn player_target_spell_is_hit_inert_like_cpp(
        &self,
        hub: wow_world_core::session::HubRef<'_>,
        spell_id: u32,
        difficulty_id: u8,
    ) -> bool {
        let Ok(spell_id_i32) = i32::try_from(spell_id) else {
            return false;
        };
        if !self.spell_has_no_unrepresented_runtime_hooks_like_cpp(hub, spell_id) {
            return false;
        }
        let Some(spell_store) = hub.catalogs.spell_catalogs.spell_store.as_ref() else {
            return false;
        };
        if spell_store.get(spell_id_i32).is_none() {
            return false;
        }
        spell_store
            .effects_for_difficulty_like_cpp(
                spell_id_i32,
                difficulty_id,
                hub.catalogs.difficulty_store.as_deref(),
            )
            .is_some_and(|effects| {
                effects
                    .iter()
                    .all(wow_data::player_target_spell_effect_is_hit_inert_like_cpp)
            })
    }
    pub fn represented_talent_spell_id_like_cpp(
        &self,
        hub: wow_world_core::session::HubRef<'_>,
        talent_id: u32,
        rank: u8,
    ) -> Option<i32> {
        hub.catalogs
            .talent_store()?
            .get(talent_id)?
            .spell_rank
            .get(usize::from(rank))
            .copied()
            .filter(|spell_id| *spell_id > 0)
    }
    pub fn represented_talent_override_spell_pair_like_cpp(
        &self,
        hub: wow_world_core::session::HubRef<'_>,
        talent_id: u32,
    ) -> Option<(i32, i32)> {
        let talent = hub.catalogs.talent_store()?.get(talent_id)?;
        (talent.overrides_spell_id > 0 && talent.spell_id > 0)
            .then_some((talent.overrides_spell_id, talent.spell_id))
    }
    pub fn cleanup_removed_spell_dual_wield_like_cpp(
        &mut self,
        hub: &mut wow_world_core::session::HubMut<'_>,
        spell_id: i32,
    ) {
        let Some(spell_store) = hub.catalogs.spell_store() else {
            return;
        };
        let Some(spell_info) = spell_store.get(spell_id) else {
            return;
        };
        if !spell_store.is_passive_like_cpp(spell_id)
            || !spell_info
                .has_effect_like_cpp(wow_data::spell::spell_effect_types::SPELL_EFFECT_DUAL_WIELD)
        {
            return;
        }
        let _ = hub.core.mutate_canonical_player_like_cpp(|player| {
            if player.unit().can_dual_wield_like_cpp() {
                player.unit_mut().set_can_dual_wield_like_cpp(false);
            }
        });
    }
    pub fn remove_represented_self_res_spell_like_cpp(
        &mut self,
        hub: &mut wow_world_core::session::HubMut<'_>,
        spell_id: i32,
    ) -> bool {
        let canonical = hub
            .core
            .with_owned_player_mut_like_cpp(|player| player.remove_self_res_spell(spell_id));
        #[cfg(any(test, feature = "test-fixtures"))]
        if canonical.is_none() && hub.core.player_handle_like_cpp.is_none() {
            let Some(index) = self
                .represented_self_res_spells_like_cpp
                .iter()
                .position(|represented| *represented == spell_id)
            else {
                return false;
            };
            self.represented_self_res_spells_like_cpp.remove(index);
            return true;
        }
        canonical.unwrap_or(false)
    }
}
