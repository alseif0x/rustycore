// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Canonical `GAMEOBJECT_TYPE_DESTRUCTIBLE_BUILDING` (`33`) runtime state and
//! transitions matching TrinityCore 3.4.3 `GameObject.cpp:1063-1074, 3540-3681`
//! and `GameObjectData.h:520-550` (Wave P2.213 / `#48`).

use super::*;

/// C++ `GameObject::Create` (`GameObject.cpp:1066`): default building max HP.
pub const DEFAULT_DESTRUCTIBLE_BUILDING_MAX_HEALTH_LIKE_CPP: u32 = 20_000;
/// C++ `GameObject::ModifyHealth` / `SetDestructibleState` (`GameObject.cpp:3578, 3623`):
/// damaged state HP threshold.
pub const DEFAULT_DESTRUCTIBLE_BUILDING_DAMAGED_THRESHOLD_LIKE_CPP: u32 = 10_000;

/// C++ `GO_FLAG_DAMAGED` (`SharedDefines.h:2907`).
pub const GO_FLAG_DAMAGED_LIKE_CPP: u32 = 0x0000_0200;
/// C++ `GO_FLAG_DESTROYED` (`SharedDefines.h:2908`).
pub const GO_FLAG_DESTROYED_LIKE_CPP: u32 = 0x0000_0400;

/// C++ `GameObjectTemplate::destructibleBuilding` `data[]` indices (`GameObjectData.h:520-550`).
pub const GAMEOBJECT_DATA_DESTRUCTIBLE_CREDIT_PROXY_CREATURE: usize = 1;
pub const GAMEOBJECT_DATA_DESTRUCTIBLE_HEALTH_REC: usize = 2;
pub const GAMEOBJECT_DATA_DESTRUCTIBLE_INTACT_EVENT: usize = 3;
pub const GAMEOBJECT_DATA_DESTRUCTIBLE_DAMAGED_EVENT: usize = 9;
pub const GAMEOBJECT_DATA_DESTRUCTIBLE_DESTROYED_EVENT: usize = 14;
pub const GAMEOBJECT_DATA_DESTRUCTIBLE_REBUILDING_TIME: usize = 16;
pub const GAMEOBJECT_DATA_DESTRUCTIBLE_MODEL_REC: usize = 18;
pub const GAMEOBJECT_DATA_DESTRUCTIBLE_REBUILDING_EVENT: usize = 19;
pub const GAMEOBJECT_DATA_DESTRUCTIBLE_DAMAGE_EVENT: usize = 22;

/// C++ `GameObjectDestructibleState` (`GameObjectData.h`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum GameObjectDestructibleStateLikeCpp {
    Intact = 0,
    Damaged = 1,
    Destroyed = 2,
    Rebuilding = 3,
}

impl GameObjectDestructibleStateLikeCpp {
    #[must_use]
    pub const fn from_misc_value(misc: i32) -> Self {
        match misc {
            1 => Self::Damaged,
            2 => Self::Destroyed,
            3 => Self::Rebuilding,
            _ => Self::Intact,
        }
    }
}

/// Template metadata extracted from `GAMEOBJECT_TYPE_DESTRUCTIBLE_BUILDING` (`GameObjectData.h:520-550`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DestructibleBuildingTemplateDataLikeCpp {
    pub base_display_id: u32,
    pub credit_proxy_creature: u32,
    pub health_rec: u32,
    pub intact_event: u32,
    pub damaged_event: u32,
    pub destroyed_event: u32,
    pub rebuilding_time: u32,
    pub destructible_model_rec: u32,
    pub rebuilding_event: u32,
    pub damage_event: u32,
}

impl DestructibleBuildingTemplateDataLikeCpp {
    #[must_use]
    pub const fn from_template_data(
        base_display_id: u32,
        data: &[u32; MAX_GAMEOBJECT_DATA],
    ) -> Self {
        Self {
            base_display_id,
            credit_proxy_creature: data[GAMEOBJECT_DATA_DESTRUCTIBLE_CREDIT_PROXY_CREATURE],
            health_rec: data[GAMEOBJECT_DATA_DESTRUCTIBLE_HEALTH_REC],
            intact_event: data[GAMEOBJECT_DATA_DESTRUCTIBLE_INTACT_EVENT],
            damaged_event: data[GAMEOBJECT_DATA_DESTRUCTIBLE_DAMAGED_EVENT],
            destroyed_event: data[GAMEOBJECT_DATA_DESTRUCTIBLE_DESTROYED_EVENT],
            rebuilding_time: data[GAMEOBJECT_DATA_DESTRUCTIBLE_REBUILDING_TIME],
            destructible_model_rec: data[GAMEOBJECT_DATA_DESTRUCTIBLE_MODEL_REC],
            rebuilding_event: data[GAMEOBJECT_DATA_DESTRUCTIBLE_REBUILDING_EVENT],
            damage_event: data[GAMEOBJECT_DATA_DESTRUCTIBLE_DAMAGE_EVENT],
        }
    }
}

/// Per-entity canonical `m_goValue.Building` state stored on [`GameObject`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameObjectDestructibleBuildingStateLikeCpp {
    pub health: u32,
    pub max_health: u32,
    pub damaged_threshold: u32,
    pub template: DestructibleBuildingTemplateDataLikeCpp,
}

impl GameObjectDestructibleBuildingStateLikeCpp {
    #[must_use]
    pub const fn new(
        max_health: u32,
        damaged_threshold: u32,
        template: DestructibleBuildingTemplateDataLikeCpp,
    ) -> Self {
        Self {
            health: max_health,
            max_health,
            damaged_threshold,
            template,
        }
    }
}

/// Display IDs resolved from `DestructibleModelData.db2` (`State1Wmo`, `State2Wmo`, `State3Wmo`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DestructibleBuildingWmoDisplaysLikeCpp {
    pub state1_wmo: u32,
    pub state2_wmo: u32,
    pub state3_wmo: u32,
}

/// Result of [`GameObject::modify_destructible_health_like_cpp`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DestructibleBuildingModifyOutcomeLikeCpp {
    pub applied: bool,
    /// C++ `change` argument (negative for damage, positive for repair).
    pub change: i32,
    pub previous_state: GameObjectDestructibleStateLikeCpp,
    pub new_state: GameObjectDestructibleStateLikeCpp,
    pub state_changed: bool,
    /// `destructibleBuilding.DamageEvent` when `change < 0` and non-zero.
    pub damage_event: Option<u32>,
    /// `DamagedEvent`, `DestroyedEvent`, or `RebuildingEvent` triggered by state change.
    pub transition_event: Option<u32>,
    pub health: u32,
    pub max_health: u32,
    pub anim_progress: u8,
}

impl GameObject {
    /// C++ `GameObject::Create` `GAMEOBJECT_TYPE_DESTRUCTIBLE_BUILDING` branch
    /// (`GameObject.cpp:1063-1074`).
    pub fn init_destructible_building_like_cpp(
        &mut self,
        template: &GameObjectTemplateLifecycleRecord,
    ) {
        let tpl = DestructibleBuildingTemplateDataLikeCpp::from_template_data(
            template.display_id,
            &template.data,
        );
        self.configure_destructible_building_like_cpp(
            DEFAULT_DESTRUCTIBLE_BUILDING_MAX_HEALTH_LIKE_CPP,
            DEFAULT_DESTRUCTIBLE_BUILDING_DAMAGED_THRESHOLD_LIKE_CPP,
            tpl,
        );
    }

    /// Initialize or reconfigure canonical destructible building HP, `GoAnimProgress`/`PercentHealth`,
    /// and the client `ParentRotation.x = f32::from_bits(DestructibleModelRec)` encoding
    /// (`GameObject.cpp:1066-1073`).
    pub fn configure_destructible_building_like_cpp(
        &mut self,
        max_health: u32,
        damaged_threshold: u32,
        template: DestructibleBuildingTemplateDataLikeCpp,
    ) {
        let max_hp = max_health.max(1);
        let threshold = damaged_threshold.min(max_hp);
        self.set_go_type(GAMEOBJECT_TYPE_DESTRUCTIBLE_BUILDING as u8);
        self.destructible_building_like_cpp = Some(
            GameObjectDestructibleBuildingStateLikeCpp::new(max_hp, threshold, template),
        );
        self.set_go_anim_progress_and_percent_health_like_cpp(u8::MAX);
        // C++ `GameObject.cpp:1070-1072`: `QuaternionData` defaults to `(0, 0, 0, 1)` and
        // `memcpy(&reinterpretId.x, &DestructibleModelRec, sizeof(float))`.
        let parent_rot = [
            f32::from_bits(template.destructible_model_rec),
            0.0,
            0.0,
            1.0,
        ];
        self.set_parent_rotation(parent_rot);
    }

    /// Sync both represented `go_anim_progress_like_cpp` and the wire `GameObjectData::PercentHealth`
    /// field (`GameObject.h:283`).
    pub fn set_go_anim_progress_and_percent_health_like_cpp(&mut self, progress: u8) {
        self.set_go_anim_progress_like_cpp(progress);
        self.set_percent_health(progress);
    }

    /// Canonical destructible building state, if initialized.
    #[must_use]
    pub const fn destructible_building_state_like_cpp(
        &self,
    ) -> Option<&GameObjectDestructibleBuildingStateLikeCpp> {
        self.destructible_building_like_cpp.as_ref()
    }

    /// C++ `GameObject::GetDestructibleState()` (`GameObject.h:358-365`).
    #[must_use]
    pub const fn destructible_state_like_cpp(&self) -> GameObjectDestructibleStateLikeCpp {
        if self.data.flags & GO_FLAG_DESTROYED_LIKE_CPP != 0 {
            GameObjectDestructibleStateLikeCpp::Destroyed
        } else if self.data.flags & GO_FLAG_DAMAGED_LIKE_CPP != 0 {
            GameObjectDestructibleStateLikeCpp::Damaged
        } else {
            GameObjectDestructibleStateLikeCpp::Intact
        }
    }

    /// Current `(health, max_health)` of a destructible building.
    #[must_use]
    pub const fn destructible_health_like_cpp(&self) -> Option<(u32, u32)> {
        match self.destructible_building_like_cpp {
            Some(ref b) => Some((b.health, b.max_health)),
            None => None,
        }
    }

    /// `DestructibleModelRec` ID for `DestructibleModelDataStore` lookup.
    #[must_use]
    pub const fn destructible_model_rec_like_cpp(&self) -> u32 {
        match self.destructible_building_like_cpp {
            Some(ref b) => b.template.destructible_model_rec,
            None => 0,
        }
    }

    /// Ensure a `GAMEOBJECT_TYPE_DESTRUCTIBLE_BUILDING` object (or legacy test GO) has
    /// canonical `m_goValue.Building` state before damage/repair/state transitions.
    fn ensure_destructible_state_initialized_like_cpp(&mut self) {
        if self.destructible_building_like_cpp.is_some() {
            return;
        }
        let tpl = DestructibleBuildingTemplateDataLikeCpp {
            base_display_id: self.data.display_id.max(0) as u32,
            ..Default::default()
        };
        let mut state = GameObjectDestructibleBuildingStateLikeCpp::new(
            DEFAULT_DESTRUCTIBLE_BUILDING_MAX_HEALTH_LIKE_CPP,
            DEFAULT_DESTRUCTIBLE_BUILDING_DAMAGED_THRESHOLD_LIKE_CPP,
            tpl,
        );
        if self.data.flags & GO_FLAG_DESTROYED_LIKE_CPP != 0 {
            state.health = 0;
        } else if self.data.flags & GO_FLAG_DAMAGED_LIKE_CPP != 0 {
            state.health = DEFAULT_DESTRUCTIBLE_BUILDING_DAMAGED_THRESHOLD_LIKE_CPP;
        }
        self.destructible_building_like_cpp = Some(state);
    }

    /// C++ `GameObject::ModifyHealth(int32 change, WorldObject* attackerOrHealer, uint32 spellId)`
    /// (`GameObject.cpp:3540-3587`).
    pub fn modify_destructible_health_like_cpp(
        &mut self,
        change: i32,
        has_attacker_or_healer: bool,
        wmo_displays: Option<DestructibleBuildingWmoDisplaysLikeCpp>,
    ) -> DestructibleBuildingModifyOutcomeLikeCpp {
        self.ensure_destructible_state_initialized_like_cpp();
        let previous_state = self.destructible_state_like_cpp();
        let (max_health, current_health, damaged_threshold, damage_event_id) = {
            let b = self
                .destructible_building_like_cpp
                .as_ref()
                .expect("initialized above");
            (
                b.max_health,
                b.health,
                b.damaged_threshold,
                b.template.damage_event,
            )
        };

        if max_health == 0 || change == 0 || (change < 0 && current_health == 0) {
            return DestructibleBuildingModifyOutcomeLikeCpp {
                applied: false,
                change,
                previous_state,
                new_state: previous_state,
                state_changed: false,
                damage_event: None,
                transition_event: None,
                health: current_health,
                max_health,
                anim_progress: self.go_anim_progress_like_cpp(),
            };
        }

        let updated_i64 =
            (i64::from(current_health) + i64::from(change)).clamp(0, i64::from(max_health));
        let next_health = updated_i64 as u32;
        if let Some(b) = self.destructible_building_like_cpp.as_mut() {
            b.health = next_health;
        }

        // C++ `SetGoAnimProgress(m_goValue.Building.Health * 255 / m_goValue.Building.MaxHealth)`.
        let anim_progress = ((u64::from(next_health) * 255) / u64::from(max_health)) as u8;
        self.set_go_anim_progress_and_percent_health_like_cpp(anim_progress);

        let damage_event = (change < 0 && damage_event_id != 0).then_some(damage_event_id);

        let new_state = if next_health == 0 {
            GameObjectDestructibleStateLikeCpp::Destroyed
        } else if next_health <= damaged_threshold {
            GameObjectDestructibleStateLikeCpp::Damaged
        } else if next_health == max_health {
            GameObjectDestructibleStateLikeCpp::Intact
        } else {
            previous_state
        };

        let (state_changed, transition_event) = if new_state != previous_state {
            let ev = self.set_destructible_state_like_cpp(
                new_state,
                has_attacker_or_healer,
                false,
                wmo_displays,
            );
            (true, ev)
        } else {
            (false, None)
        };

        DestructibleBuildingModifyOutcomeLikeCpp {
            applied: true,
            change,
            previous_state,
            new_state,
            state_changed,
            damage_event,
            transition_event,
            health: next_health,
            max_health,
            anim_progress,
        }
    }

    /// C++ `GameObject::SetDestructibleState(GameObjectDestructibleState state, WorldObject* attackerOrHealer, bool setHealth)`
    /// (`GameObject.cpp:3589-3681`).
    ///
    /// Returns the `sEventScripts` game-event ID to trigger (`DamagedEvent` / `DestroyedEvent` /
    /// `RebuildingEvent`) when non-zero and `has_attacker_or_healer` is `true`.
    pub fn set_destructible_state_like_cpp(
        &mut self,
        state: GameObjectDestructibleStateLikeCpp,
        has_attacker_or_healer: bool,
        set_health: bool,
        wmo_displays: Option<DestructibleBuildingWmoDisplaysLikeCpp>,
    ) -> Option<u32> {
        self.ensure_destructible_state_initialized_like_cpp();
        let (
            base_display_id,
            max_health,
            damaged_threshold,
            damaged_ev,
            destroyed_ev,
            rebuilding_ev,
        ) = {
            let b = self
                .destructible_building_like_cpp
                .as_ref()
                .expect("initialized above");
            (
                b.template.base_display_id,
                b.max_health,
                b.damaged_threshold,
                b.template.damaged_event,
                b.template.destroyed_event,
                b.template.rebuilding_event,
            )
        };
        let cleared_flags =
            self.data.flags & !(GO_FLAG_DAMAGED_LIKE_CPP | GO_FLAG_DESTROYED_LIKE_CPP);

        match state {
            GameObjectDestructibleStateLikeCpp::Intact => {
                self.set_flags(cleared_flags);
                self.set_go_state(GoState::Ready);
                if base_display_id != 0 {
                    self.set_display_id(base_display_id);
                }
                if set_health {
                    if let Some(b) = self.destructible_building_like_cpp.as_mut() {
                        b.health = b.max_health;
                    }
                    self.set_go_anim_progress_and_percent_health_like_cpp(u8::MAX);
                }
                let _ = self.enable_represented_gameobject_collision_like_cpp(true);
                None
            }
            GameObjectDestructibleStateLikeCpp::Damaged => {
                let trigger = (has_attacker_or_healer && damaged_ev != 0).then_some(damaged_ev);
                self.set_flags(cleared_flags | GO_FLAG_DAMAGED_LIKE_CPP);
                self.set_go_state(GoState::Ready);
                let mut model_id = base_display_id;
                if let Some(wmo) = wmo_displays
                    && wmo.state1_wmo != 0
                {
                    model_id = wmo.state1_wmo;
                }
                if model_id != 0 {
                    self.set_display_id(model_id);
                }
                if set_health {
                    let denom = max_health.max(1);
                    let hp = damaged_threshold.min(denom);
                    if let Some(b) = self.destructible_building_like_cpp.as_mut() {
                        b.health = hp;
                    }
                    let progress = ((u64::from(hp) * 255) / u64::from(denom)) as u8;
                    self.set_go_anim_progress_and_percent_health_like_cpp(progress);
                }
                trigger
            }
            GameObjectDestructibleStateLikeCpp::Destroyed => {
                let trigger = (has_attacker_or_healer && destroyed_ev != 0).then_some(destroyed_ev);
                self.set_flags(cleared_flags | GO_FLAG_DESTROYED_LIKE_CPP);
                self.set_go_state(GoState::Destroyed);
                let mut model_id = base_display_id;
                if let Some(wmo) = wmo_displays
                    && wmo.state2_wmo != 0
                {
                    model_id = wmo.state2_wmo;
                }
                if model_id != 0 {
                    self.set_display_id(model_id);
                }
                if set_health {
                    if let Some(b) = self.destructible_building_like_cpp.as_mut() {
                        b.health = 0;
                    }
                    self.set_go_anim_progress_and_percent_health_like_cpp(0);
                }
                let _ = self.enable_represented_gameobject_collision_like_cpp(false);
                trigger
            }
            GameObjectDestructibleStateLikeCpp::Rebuilding => {
                let trigger =
                    (has_attacker_or_healer && rebuilding_ev != 0).then_some(rebuilding_ev);
                self.set_flags(cleared_flags);
                self.set_go_state(GoState::Ready);
                let mut model_id = base_display_id;
                if let Some(wmo) = wmo_displays
                    && wmo.state3_wmo != 0
                {
                    model_id = wmo.state3_wmo;
                }
                if model_id != 0 {
                    self.set_display_id(model_id);
                }
                if set_health {
                    if let Some(b) = self.destructible_building_like_cpp.as_mut() {
                        b.health = b.max_health;
                    }
                    self.set_go_anim_progress_and_percent_health_like_cpp(u8::MAX);
                }
                let _ = self.enable_represented_gameobject_collision_like_cpp(true);
                trigger
            }
        }
    }
}
