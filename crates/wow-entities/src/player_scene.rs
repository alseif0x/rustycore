// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Canonical per-player standalone scene state (`SceneMgr`, `SceneMgr.{h,cpp}`, `SceneDefines.h`).
//!
//! Placed beside `player_gameplay_state.rs` so `Player` owns scene lifetime directly (matching
//! C++ `Player::m_sceneMgr` and ensuring automatic cleanup on logout) without growing the
//! `wow-entities/src/player` logical owner hotspot.

use wow_core::ObjectGuid;

/// C++ `SceneFlag::FadeToBlackscreenOnComplete` (`SceneDefines.h:26`).
pub const SCENE_FLAG_FADE_TO_BLACKSCREEN_ON_COMPLETE_LIKE_CPP: u32 = 0x02;
/// C++ `SceneFlag::NotCancelable` (`SceneDefines.h:27`).
pub const SCENE_FLAG_NOT_CANCELABLE_LIKE_CPP: u32 = 0x04;
/// C++ `SceneFlag::FadeToBlackscreenOnCancel` (`SceneDefines.h:28`).
pub const SCENE_FLAG_FADE_TO_BLACKSCREEN_ON_CANCEL_LIKE_CPP: u32 = 0x08;

/// Outcome of `SceneMgr::OnSceneComplete` / `SceneMgr::OnSceneCancel` (`SceneMgr.cpp:117-161`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerSceneEndOutcomeLikeCpp {
    pub scene_id: u32,
    pub send_cancel_scene: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ActivePlayerSceneLikeCpp {
    scene_instance_id: u32,
    scene_id: u32,
    playback_flags: u32,
}

/// Queued `SMSG_PLAY_SCENE` payload awaiting `SceneMgr::TriggerDelayedScenes`
/// (`SceneMgr.cpp:75-76, 241-247`, `Player.cpp:23660`) while `!IsInWorld()`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DelayedPlaySceneLikeCpp {
    pub scene_id: u32,
    pub playback_flags: u32,
    pub scene_instance_id: u32,
    pub scene_script_package_id: u32,
    pub transport_guid: ObjectGuid,
    pub location: [f32; 4],
    pub encrypted: bool,
}

/// Active and delayed standalone scenes tracked for a single canonical `Player`.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct PlayerSceneStateLikeCpp {
    next_instance_id: u32,
    active: Vec<ActivePlayerSceneLikeCpp>,
    delayed: Vec<DelayedPlaySceneLikeCpp>,
}

impl PlayerSceneStateLikeCpp {
    /// Allocate the next 1-based `scene_instance_id` and record an active scene
    /// (`SceneMgr::PlaySceneByTemplate`, `SceneMgr.cpp:36-81`).
    pub fn allocate_like_cpp(&mut self, scene_id: u32, playback_flags: u32) -> u32 {
        let mut next = self.next_instance_id.wrapping_add(1);
        if next == 0 {
            next = 1;
        }
        self.next_instance_id = next;
        self.active.push(ActivePlayerSceneLikeCpp {
            scene_instance_id: next,
            scene_id,
            playback_flags,
        });
        next
    }

    /// Returns `true` if `scene_instance_id` is currently active.
    #[must_use]
    pub fn has_scene_like_cpp(&self, scene_instance_id: u32) -> bool {
        self.active
            .iter()
            .any(|s| s.scene_instance_id == scene_instance_id)
    }

    /// Returns the number of active standalone scenes.
    #[must_use]
    pub fn active_count_like_cpp(&self) -> usize {
        self.active.len()
    }

    /// Iterate over currently active standalone `scene_id`s (for `CONDITION_ACTIVE_SCENE`).
    pub fn active_scene_ids_like_cpp(&self) -> impl Iterator<Item = u32> + '_ {
        self.active.iter().map(|s| s.scene_id)
    }

    /// Queue a `PlayScene` payload while the player is not yet in world (`SceneMgr.cpp:75-76`).
    pub fn push_delayed_like_cpp(&mut self, scene: DelayedPlaySceneLikeCpp) {
        self.delayed.push(scene);
    }

    /// Drain all queued delayed scenes in FIFO order (`SceneMgr::TriggerDelayedScenes`,
    /// `SceneMgr.cpp:241-247`).
    pub fn take_delayed_scenes_like_cpp(&mut self) -> Vec<DelayedPlaySceneLikeCpp> {
        std::mem::take(&mut self.delayed)
    }

    /// Returns the number of pending delayed `PlayScene` payloads.
    #[must_use]
    pub fn delayed_count_like_cpp(&self) -> usize {
        self.delayed.len()
    }

    /// Server-side `SceneMgr::CancelSceneBySceneId` (`SceneMgr.cpp:178-188`):
    /// removes all active instances matching `scene_id` (and drops any matching
    /// still-queued `_delayedScenes` payloads so an offline cancel never replays
    /// on login) and returns their instance IDs.
    pub fn cancel_by_scene_id_like_cpp(&mut self, scene_id: u32) -> Vec<u32> {
        let mut removed = Vec::new();
        self.active.retain(|entry| {
            if entry.scene_id == scene_id {
                removed.push(entry.scene_instance_id);
                false
            } else {
                true
            }
        });
        if !removed.is_empty() {
            self.delayed
                .retain(|d| !removed.contains(&d.scene_instance_id));
        }
        removed
    }

    /// Client-initiated `SceneMgr::OnSceneComplete` (`SceneMgr.cpp:142-161`).
    /// Returns `None` if `scene_instance_id` is not active.
    pub fn complete_like_cpp(
        &mut self,
        scene_instance_id: u32,
    ) -> Option<PlayerSceneEndOutcomeLikeCpp> {
        let pos = self
            .active
            .iter()
            .position(|s| s.scene_instance_id == scene_instance_id)?;
        let entry = self.active.remove(pos);
        Some(PlayerSceneEndOutcomeLikeCpp {
            scene_id: entry.scene_id,
            send_cancel_scene: entry.playback_flags
                & SCENE_FLAG_FADE_TO_BLACKSCREEN_ON_COMPLETE_LIKE_CPP
                != 0,
        })
    }

    /// Client-initiated `SceneMgr::OnSceneCancel` (`SceneMgr.cpp:117-140`).
    /// Returns `None` if `scene_instance_id` is not active or has `SceneFlag::NotCancelable`.
    pub fn cancel_like_cpp(
        &mut self,
        scene_instance_id: u32,
    ) -> Option<PlayerSceneEndOutcomeLikeCpp> {
        let pos = self
            .active
            .iter()
            .position(|s| s.scene_instance_id == scene_instance_id)?;
        if self.active[pos].playback_flags & SCENE_FLAG_NOT_CANCELABLE_LIKE_CPP != 0 {
            return None;
        }
        let entry = self.active.remove(pos);
        Some(PlayerSceneEndOutcomeLikeCpp {
            scene_id: entry.scene_id,
            send_cancel_scene: entry.playback_flags
                & SCENE_FLAG_FADE_TO_BLACKSCREEN_ON_CANCEL_LIKE_CPP
                != 0,
        })
    }
}
