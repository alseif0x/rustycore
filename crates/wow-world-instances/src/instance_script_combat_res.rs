// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Non-nesting combat-resurrection charge consumption (`InstanceScript::UseCombatResurrection`,
//! `InstanceScript.cpp:929-934`, `MiscHandler.cpp:461-473`). Placed beside `instance_script.rs`
//! (`986L`) to keep it under the `1,000L` physical file budget.

use crate::instance_script::INSTANCE_SCRIPT_REGISTRY;

/// Result of attempting to consume one combat-resurrection charge during
/// `WorldSession::HandleResurrectResponse` (`MiscHandler.cpp:461-473`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CombatResurrectionUseOutcomeLikeCpp {
    /// No registered `InstanceScript` or no encounter currently `InProgress`.
    NotApplicable,
    /// An encounter is `InProgress`, but `combat_resurrections.charges() == 0`.
    NoCharges,
    /// One charge was decremented and synced into `combat_res_charges`; caller must broadcast
    /// `SMSG_INSTANCE_ENCOUNTER_IN_COMBAT_RESURRECTION` (`0x27BB`, `CONNECTION_TYPE_INSTANCE`)
    /// to all in-world players on `(map_id, instance_id)`.
    Consumed,
}

/// Atomically check `IsEncounterInProgress()` and consume one combat-resurrection charge under a
/// single short `INSTANCE_SCRIPT_REGISTRY` lock (never nested with `MapManager`).
#[must_use]
pub fn instance_script_try_use_combat_resurrection_like_cpp(
    map_id: u16,
    instance_id: u32,
) -> CombatResurrectionUseOutcomeLikeCpp {
    let Ok(mut reg) = INSTANCE_SCRIPT_REGISTRY.lock() else {
        return CombatResurrectionUseOutcomeLikeCpp::NotApplicable;
    };
    let Some(script) = reg.get_mut(&(map_id, instance_id)) else {
        return CombatResurrectionUseOutcomeLikeCpp::NotApplicable;
    };
    if !script.is_encounter_in_progress_like_cpp() {
        return CombatResurrectionUseOutcomeLikeCpp::NotApplicable;
    }
    if script.combat_resurrections.charges() == 0 {
        return CombatResurrectionUseOutcomeLikeCpp::NoCharges;
    }
    let _ = script.combat_resurrections.use_charge_like_cpp();
    script.combat_res_charges = script.combat_resurrections.charges();
    CombatResurrectionUseOutcomeLikeCpp::Consumed
}

/// Non-nesting read-only exhaustion check for `SpellInfo::CheckTarget`
/// (`SPELL_ATTR8_ENFORCE_IN_COMBAT_RESSURECTION_LIMIT`, `SpellInfo.cpp:2320-2325`):
/// returns `true` iff `(map_id, instance_id)` has an `InProgress` encounter and `0` charges.
#[must_use]
pub fn instance_script_is_combat_resurrection_exhausted_like_cpp(
    map_id: u16,
    instance_id: u32,
) -> bool {
    if instance_id == 0 {
        return false;
    }
    let Ok(reg) = INSTANCE_SCRIPT_REGISTRY.lock() else {
        return false;
    };
    reg.get(&(map_id, instance_id)).is_some_and(|script| {
        script.is_encounter_in_progress_like_cpp() && script.combat_resurrections.charges() == 0
    })
}

pub(crate) fn ensure_combat_resurrection_probe_registered_like_cpp() {
    wow_world_core::combat_res_probe::register_combat_resurrection_exhausted_probe_like_cpp(
        instance_script_is_combat_resurrection_exhausted_like_cpp,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        EncounterStateLikeCpp, InstanceScriptStateLikeCpp, instance_script_clear_like_cpp,
        instance_script_combat_resurrections_like_cpp, instance_script_register_like_cpp,
    };

    #[test]
    fn try_use_combat_resurrection_gates_on_in_progress_and_charges() {
        let (map_id, instance_id) = (533_u16, 107_001_u32);
        instance_script_clear_like_cpp(map_id, instance_id);
        assert_eq!(
            instance_script_try_use_combat_resurrection_like_cpp(map_id, instance_id),
            CombatResurrectionUseOutcomeLikeCpp::NotApplicable
        );

        let mut script =
            InstanceScriptStateLikeCpp::new_like_cpp(map_id, instance_id, [b'N', b'X'], 1);
        script.combat_resurrections.initialize_like_cpp(1, 540_000);
        script.combat_res_charges = 1;
        instance_script_register_like_cpp(script);

        // Encounter not in progress -> does not consume charge.
        assert_eq!(
            instance_script_try_use_combat_resurrection_like_cpp(map_id, instance_id),
            CombatResurrectionUseOutcomeLikeCpp::NotApplicable
        );
        assert_eq!(
            instance_script_combat_resurrections_like_cpp(map_id, instance_id)
                .unwrap()
                .charges(),
            1
        );

        // Mark boss 0 InProgress -> first call consumes 1 -> 0, second returns NoCharges.
        if let Some(s) = INSTANCE_SCRIPT_REGISTRY
            .lock()
            .unwrap()
            .get_mut(&(map_id, instance_id))
        {
            s.bosses[0].state = EncounterStateLikeCpp::InProgress;
        }
        assert_eq!(
            instance_script_try_use_combat_resurrection_like_cpp(map_id, instance_id),
            CombatResurrectionUseOutcomeLikeCpp::Consumed
        );
        assert_eq!(
            instance_script_combat_resurrections_like_cpp(map_id, instance_id)
                .unwrap()
                .charges(),
            0
        );
        assert_eq!(
            instance_script_try_use_combat_resurrection_like_cpp(map_id, instance_id),
            CombatResurrectionUseOutcomeLikeCpp::NoCharges
        );
        assert!(instance_script_is_combat_resurrection_exhausted_like_cpp(
            map_id,
            instance_id
        ));
        assert!(
            wow_world_core::combat_res_probe::is_combat_resurrection_exhausted_like_cpp(
                map_id,
                instance_id
            )
        );
        assert!(!instance_script_is_combat_resurrection_exhausted_like_cpp(
            map_id, 0
        ));
        instance_script_clear_like_cpp(map_id, instance_id);
        assert!(
            !wow_world_core::combat_res_probe::is_combat_resurrection_exhausted_like_cpp(
                map_id,
                instance_id
            )
        );
    }
}
