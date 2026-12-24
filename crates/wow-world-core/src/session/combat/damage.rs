use crate::session::RepresentedScalingStatContextLikeCpp;
use crate::session::state::SessionCore;
use wow_core::ObjectGuid;

pub const DAMAGE_EXHAUSTED_LIKE_CPP: u8 = 0;
pub const DAMAGE_DROWNING_LIKE_CPP: u8 = 1;
pub const DAMAGE_FALL_LIKE_CPP: u8 = 2;
pub const DAMAGE_LAVA_LIKE_CPP: u8 = 3;
pub const DAMAGE_SLIME_LIKE_CPP: u8 = 4;
pub const DAMAGE_FIRE_LIKE_CPP: u8 = 5;
pub const DAMAGE_FALL_TO_VOID_LIKE_CPP: u8 = 6;

/// Owned damage facts; native health stays full width through publication.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerDamageResultLikeCpp {
    pub health_before: u64,
    pub health_after: u64,
    pub max_health: u64,
    pub applied_damage: u32,
    pub killed: bool,
}

impl SessionCore {
    pub fn send_environmental_damage_log_like_cpp(
        &self,
        victim: ObjectGuid,
        damage_type: u8,
        amount: u32,
        resisted: u32,
        absorbed: u32,
    ) {
        // C++ Opcodes.cpp:1373 registers SMSG_ENVIRONMENTAL_DAMAGE_LOG on REALM.
        self.send_packet_realm(&wow_packet::packets::combat::EnvironmentalDamageLog {
            victim,
            damage_type: if damage_type == DAMAGE_FALL_TO_VOID_LIKE_CPP {
                DAMAGE_FALL_LIKE_CPP
            } else {
                damage_type
            },
            amount: amount.min(i32::MAX as u32) as i32,
            resisted: resisted.min(i32::MAX as u32) as i32,
            absorbed: absorbed.min(i32::MAX as u32) as i32,
        });
    }
}

impl crate::session::HubMut<'_> {
    #[cfg(any(test, feature = "test-fixtures"))]
    pub fn set_player_normal_damage_immune_like_cpp(&mut self, immune: bool) {
        let canonical = self
            .core
            .with_owned_player_mut_like_cpp(|player| {
                player.set_normal_damage_immune_like_cpp(immune)
            })
            .is_some();
        if canonical || self.core.player_handle_like_cpp.is_none() {
            self.fixtures.combat.player_normal_damage_immune_like_cpp = immune;
        }
    }

    #[cfg(any(test, feature = "test-fixtures"))]
    pub fn set_player_environmental_damage_immune_like_cpp(&mut self, immune: bool) {
        let canonical = self
            .core
            .with_owned_player_mut_like_cpp(|player| {
                player.set_environmental_damage_immune_like_cpp(immune)
            })
            .is_some();
        if canonical || self.core.player_handle_like_cpp.is_none() {
            self.fixtures
                .combat
                .player_environmental_damage_immune_like_cpp = immune;
        }
    }
}

impl crate::session::HubRef<'_> {
    /// Preserve C++ call/enqueue order for
    /// `AttackerStateUpdate -> self share -> primary health` across the instance
    /// and realm connections for `SPELL_AURA_SHARE_DAMAGE_PCT`. Cross-connection
    /// network delivery order is not guaranteed.
    pub fn publish_self_share_health_like_cpp(
        &self,
        command: &crate::session::mailbox::ApplyCreatureMeleeDamageLikeCppCommand,
    ) {
        for health in &command.self_share_health_updates {
            self.core
                .send_player_health_update_like_cpp(command.victim_guid, *health);
        }
    }

    pub fn represented_resistances_with_scaling_armor_like_cpp(
        &self,
        resistances: &[i16; 7],
        scaling_context: Option<RepresentedScalingStatContextLikeCpp>,
    ) -> [i16; 7] {
        crate::session::OwnedItemModifiersAccessLikeCpp::represented_resistances_with_scaling_armor_like_cpp(
            resistances,
            scaling_context,
        )
    }
}

impl crate::session::OwnedItemModifiersAccessLikeCpp<'_> {
    pub fn represented_resistances_with_scaling_armor_like_cpp(
        resistances: &[i16; 7],
        scaling_context: Option<RepresentedScalingStatContextLikeCpp>,
    ) -> [i16; 7] {
        let mut adjusted = *resistances;
        if let Some(context) = scaling_context {
            if context.armor_mod > 0 {
                adjusted[0] = i16::try_from(context.armor_mod).unwrap_or(i16::MAX);
            } else if context.armor_mod < 0 {
                adjusted[0] = i16::MIN;
            }
        }
        adjusted
    }
}

impl crate::session::HubRef<'_> {
    /// Scale environmental damage by `SPELL_AURA_MOD_ENVIRONMENTAL_DAMAGE_TAKEN` (`436`),
    /// matching `Player::EnvironmentalDamage` (`Player.cpp:626`, `uint32 *= float`).
    /// Returns `base_damage` unchanged when aura authority or catalogs are absent in
    /// incomplete fixtures.
    #[must_use]
    pub fn apply_environmental_damage_taken_auras_like_cpp(&self, base_damage: u32) -> u32 {
        if base_damage == 0 {
            return 0;
        }
        let mult = self
            .core
            .with_owned_player_like_cpp(|player| {
                crate::session::PlayerStatAuraView::environmental_damage_taken_multiplier(
                    player,
                    self.catalogs.player_stat_aura_catalogs(),
                )
            })
            .flatten()
            .unwrap_or(1.0);
        if !mult.is_finite() || mult <= 0.0 {
            0
        } else {
            ((base_damage as f32) * mult) as u32
        }
    }

    pub fn resolved_player_damage_control_like_cpp(
        &self,
    ) -> Option<wow_entities::PlayerDamageControlStateLikeCpp> {
        let canonical = self
            .core
            .with_owned_player_like_cpp(|player| player.damage_control_like_cpp());
        #[cfg(any(test, feature = "test-fixtures"))]
        if canonical.is_none() && self.core.player_handle_like_cpp.is_none() {
            return Some(wow_entities::PlayerDamageControlStateLikeCpp {
                cheat_god: self.fixtures.combat.player_cheat_god_like_cpp,
                normal_damage_immune: self.fixtures.combat.player_normal_damage_immune_like_cpp,
                environmental_damage_immune: self
                    .fixtures
                    .combat
                    .player_environmental_damage_immune_like_cpp,
            });
        }
        canonical
    }
}

#[cfg(any(test, feature = "test-fixtures"))]
impl crate::session::HubMut<'_> {
    /// Apply damage to the canonical Player owner and return
    /// `(before, after, max, applied, killed)`.
    pub fn apply_owned_player_damage_like_cpp(
        &mut self,
        requested_damage: u32,
        lethal_death_state: wow_constants::DeathState,
    ) -> Option<(u32, u32, u32, u32, bool)> {
        let canonical = self.core.with_owned_player_mut_like_cpp(|player| {
            let max_health = player
                .unit()
                .data()
                .max_health
                .clamp(1, u64::from(u32::MAX)) as u32;
            let before = player.unit().data().health.min(u64::from(max_health)) as u32;
            if !player.unit().is_alive() || before == 0 {
                return (before, before, max_health, 0, false);
            }
            let applied = requested_damage.min(before);
            let after = before.saturating_sub(applied);
            let killed = applied > 0 && after == 0;
            if killed {
                player.unit_mut().set_death_state(lethal_death_state);
            }
            player.unit_mut().set_health(u64::from(after));
            (before, after, max_health, applied, killed)
        });
        #[cfg(any(test, feature = "test-fixtures"))]
        if canonical.is_none() && self.core.player_handle_like_cpp.is_none() {
            let max_health = self.fixtures.combat.player_max_health_like_cpp.max(1);
            let before = self.fixtures.combat.player_health_like_cpp.min(max_health);
            if !self.fixtures.combat.player_alive_like_cpp || before == 0 {
                return Some((before, before, max_health, 0, false));
            }
            let applied = requested_damage.min(before);
            let after = before.saturating_sub(applied);
            let killed = applied > 0 && after == 0;
            self.fixtures.combat.player_health_like_cpp = after;
            self.fixtures.combat.player_alive_like_cpp = !killed;
            return Some((before, after, max_health, applied, killed));
        }
        canonical
    }
}

impl crate::session::HubMut<'_> {
    /// Apply school spell damage to the canonical Player owner after running
    /// C++ `SpellDamageBonusTaken` (`14`/`87`) and `CalcAbsorbResist` (`69`/`97`),
    /// returning `(before, after, max, applied, absorbed, killed)`.
    pub fn apply_owned_player_school_damage_with_absorbs_like_cpp(
        &mut self,
        school_mask: u32,
        incoming_damage: u32,
        lethal_death_state: wow_constants::DeathState,
    ) -> Option<(u32, u32, u32, u32, u32, bool)> {
        self.core.with_owned_player_mut_like_cpp(|player| {
            let max_health = player
                .unit()
                .data()
                .max_health
                .clamp(1, u64::from(u32::MAX)) as u32;
            let before = player.unit().data().health.min(u64::from(max_health)) as u32;
            if !player.unit().is_alive() || before == 0 {
                return (before, before, max_health, 0, 0, false);
            }
            let mut mana = u32::try_from(player.unit().data().power[0]).unwrap_or(0);
            let initial_mana = mana;
            let (final_dmg, absorbed, _) = player
                .unit_mut()
                .subsystems_mut()
                .auras
                .apply_incoming_damage_mitigation_and_absorbs_like_cpp(
                    school_mask,
                    incoming_damage,
                    &mut mana,
                );
            if mana != initial_mana {
                player
                    .unit_mut()
                    .set_power(wow_constants::PowerType::Mana, mana as i32);
            }
            let applied = final_dmg.min(before);
            let after = before.saturating_sub(applied);
            let killed = applied > 0 && after == 0;
            if killed {
                player.unit_mut().set_death_state(lethal_death_state);
            }
            player.unit_mut().set_health(u64::from(after));
            (before, after, max_health, applied, absorbed, killed)
        })
    }
}
