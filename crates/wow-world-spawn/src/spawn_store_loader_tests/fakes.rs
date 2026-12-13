// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Recording and fake persistence ports for spawn-store loader tests.

use super::*;

pub(super) struct FakeGameEventConditionSavePersistenceLikeCpp {
    pub(super) outcome: wow_persistence::GameEventConditionSaveLoadOutcomeLikeCpp,
}

impl wow_persistence::GameEventPersistencePortLikeCpp
    for FakeGameEventConditionSavePersistenceLikeCpp
{
    fn load_condition_saves_like_cpp<'a>(
        &'a self,
    ) -> wow_persistence::PersistenceFutureLikeCpp<
        'a,
        wow_persistence::GameEventConditionSaveLoadOutcomeLikeCpp,
    > {
        Box::pin(async { self.outcome.clone() })
    }

    fn execute_mutation_like_cpp<'a>(
        &'a self,
        _mutation: wow_persistence::GameEventPersistenceMutationLikeCpp,
    ) -> wow_persistence::PersistenceFutureLikeCpp<
        'a,
        wow_persistence::GameEventPersistenceMutationOutcomeLikeCpp,
    > {
        Box::pin(async { wow_persistence::GameEventPersistenceMutationOutcomeLikeCpp::Applied })
    }
}

pub(super) struct RecordingGameEventWorldCatalogLikeCpp {
    pub(super) calls: Arc<Mutex<Vec<&'static str>>>,
    pub(super) fail_prefix: bool,
    pub(super) fail_suffix: bool,
}

pub(super) struct RecordingCanonicalSpawnCatalogLikeCpp {
    pub(super) calls: Arc<Mutex<Vec<&'static str>>>,
    pub(super) fail_on: Option<&'static str>,
}

impl RecordingCanonicalSpawnCatalogLikeCpp {
    fn rows<T>(&self, name: &'static str, rows: T) -> CanonicalSpawnCatalogLoadOutcomeLikeCpp<T> {
        self.calls.lock().unwrap().push(name);
        if self.fail_on == Some(name) {
            CanonicalSpawnCatalogLoadOutcomeLikeCpp::Failed {
                reason: format!("{name} failed"),
            }
        } else {
            CanonicalSpawnCatalogLoadOutcomeLikeCpp::Loaded(rows)
        }
    }
}

impl CanonicalSpawnCatalogPersistencePortLikeCpp for RecordingCanonicalSpawnCatalogLikeCpp {
    fn load_creature_spawns_like_cpp(
        &self,
    ) -> wow_persistence::PersistenceFutureLikeCpp<
        '_,
        CanonicalSpawnCatalogLoadOutcomeLikeCpp<
            Vec<wow_persistence::CreatureSpawnPersistenceRowLikeCpp>,
        >,
    > {
        Box::pin(async move { self.rows("creature-spawns", Vec::new()) })
    }

    fn load_waypoint_paths_like_cpp(
        &self,
    ) -> wow_persistence::PersistenceFutureLikeCpp<
        '_,
        CanonicalSpawnCatalogLoadOutcomeLikeCpp<wow_persistence::WaypointPathCatalogLikeCpp>,
    > {
        Box::pin(async move {
            self.rows(
                "waypoints",
                wow_persistence::WaypointPathCatalogLikeCpp {
                    paths: Vec::new(),
                    nodes: Vec::new(),
                },
            )
        })
    }

    fn load_creature_formations_like_cpp(
        &self,
    ) -> wow_persistence::PersistenceFutureLikeCpp<
        '_,
        CanonicalSpawnCatalogLoadOutcomeLikeCpp<
            Vec<wow_persistence::CreatureFormationPersistenceRowLikeCpp>,
        >,
    > {
        Box::pin(async move { self.rows("formations", Vec::new()) })
    }

    fn load_gameobject_spawns_like_cpp(
        &self,
    ) -> wow_persistence::PersistenceFutureLikeCpp<
        '_,
        CanonicalSpawnCatalogLoadOutcomeLikeCpp<
            Vec<wow_persistence::GameObjectSpawnPersistenceRowLikeCpp>,
        >,
    > {
        Box::pin(async move { self.rows("gameobject-spawns", Vec::new()) })
    }

    fn load_area_trigger_spawns_like_cpp(
        &self,
    ) -> wow_persistence::PersistenceFutureLikeCpp<
        '_,
        CanonicalSpawnCatalogLoadOutcomeLikeCpp<
            Vec<wow_persistence::AreaTriggerSpawnPersistenceRowLikeCpp>,
        >,
    > {
        Box::pin(async move { self.rows("area-trigger-spawns", Vec::new()) })
    }

    fn load_linked_respawns_like_cpp(
        &self,
    ) -> wow_persistence::PersistenceFutureLikeCpp<
        '_,
        CanonicalSpawnCatalogLoadOutcomeLikeCpp<
            Vec<wow_persistence::LinkedRespawnPersistenceRowLikeCpp>,
        >,
    > {
        Box::pin(async move { self.rows("linked-respawns", Vec::new()) })
    }

    fn load_pool_templates_like_cpp(
        &self,
    ) -> wow_persistence::PersistenceFutureLikeCpp<
        '_,
        CanonicalSpawnCatalogLoadOutcomeLikeCpp<Vec<PoolTemplateRowLikeCpp>>,
    > {
        Box::pin(async move {
            self.rows(
                "pool-templates",
                vec![PoolTemplateRowLikeCpp {
                    entry: 42,
                    max_limit: 1,
                }],
            )
        })
    }

    fn load_pool_members_like_cpp(
        &self,
        kind: PoolMemberKindPersistenceLikeCpp,
    ) -> wow_persistence::PersistenceFutureLikeCpp<
        '_,
        CanonicalSpawnCatalogLoadOutcomeLikeCpp<Vec<PoolMemberRowLikeCpp>>,
    > {
        let name = match kind {
            PoolMemberKindPersistenceLikeCpp::Creature => "pool-creatures",
            PoolMemberKindPersistenceLikeCpp::GameObject => "pool-gameobjects",
            PoolMemberKindPersistenceLikeCpp::Pool => "pool-pools",
        };
        Box::pin(async move { self.rows(name, Vec::new()) })
    }

    fn load_pool_autospawn_candidates_like_cpp(
        &self,
    ) -> wow_persistence::PersistenceFutureLikeCpp<
        '_,
        CanonicalSpawnCatalogLoadOutcomeLikeCpp<
            Vec<wow_persistence::PoolAutospawnCandidatePersistenceRowLikeCpp>,
        >,
    > {
        Box::pin(async move { self.rows("pool-autospawn", Vec::new()) })
    }

    fn load_spawn_group_members_like_cpp(
        &self,
    ) -> wow_persistence::PersistenceFutureLikeCpp<
        '_,
        CanonicalSpawnCatalogLoadOutcomeLikeCpp<
            Vec<wow_persistence::SpawnGroupMemberPersistenceRowLikeCpp>,
        >,
    > {
        Box::pin(async move { self.rows("spawn-groups", Vec::new()) })
    }
}

pub(super) struct RecordingWorldStateStartupLikeCpp {
    pub(super) calls: Arc<Mutex<Vec<&'static str>>>,
    pub(super) fail: bool,
}

impl WorldStateStartupPersistencePortLikeCpp for RecordingWorldStateStartupLikeCpp {
    fn load_world_then_character_like_cpp(
        &self,
    ) -> wow_persistence::PersistenceFutureLikeCpp<
        '_,
        wow_persistence::WorldStateStartupLoadOutcomeLikeCpp,
    > {
        Box::pin(async move {
            self.calls.lock().unwrap().push("world-then-characters");
            if self.fail {
                wow_persistence::WorldStateStartupLoadOutcomeLikeCpp::Failed {
                    reason: "world-state failed".to_owned(),
                }
            } else {
                wow_persistence::WorldStateStartupLoadOutcomeLikeCpp::Loaded(
                    wow_persistence::WorldStateStartupCatalogLikeCpp {
                        templates: Vec::new(),
                        saved_values: Vec::new(),
                    },
                )
            }
        })
    }
}

impl GameEventWorldCatalogPersistencePortLikeCpp for RecordingGameEventWorldCatalogLikeCpp {
    fn load_prefix_like_cpp(
        &self,
    ) -> wow_persistence::PersistenceFutureLikeCpp<
        '_,
        GameEventWorldCatalogLoadOutcomeLikeCpp<GameEventWorldCatalogPrefixLikeCpp>,
    > {
        Box::pin(async move {
            self.calls.lock().unwrap().push("world-prefix");
            if self.fail_prefix {
                GameEventWorldCatalogLoadOutcomeLikeCpp::Failed {
                    reason: "prefix failed".to_owned(),
                }
            } else {
                GameEventWorldCatalogLoadOutcomeLikeCpp::Loaded(empty_game_event_prefix_like_cpp())
            }
        })
    }

    fn load_suffix_like_cpp(
        &self,
    ) -> wow_persistence::PersistenceFutureLikeCpp<
        '_,
        GameEventWorldCatalogLoadOutcomeLikeCpp<GameEventWorldCatalogSuffixLikeCpp>,
    > {
        Box::pin(async move {
            self.calls.lock().unwrap().push("world-suffix");
            if self.fail_suffix {
                GameEventWorldCatalogLoadOutcomeLikeCpp::Failed {
                    reason: "suffix failed".to_owned(),
                }
            } else {
                GameEventWorldCatalogLoadOutcomeLikeCpp::Loaded(empty_game_event_suffix_like_cpp())
            }
        })
    }
}

pub(super) struct RecordingGameEventConditionSaveLikeCpp {
    pub(super) calls: Arc<Mutex<Vec<&'static str>>>,
    pub(super) fail: bool,
}

impl wow_persistence::GameEventPersistencePortLikeCpp for RecordingGameEventConditionSaveLikeCpp {
    fn load_condition_saves_like_cpp<'a>(
        &'a self,
    ) -> wow_persistence::PersistenceFutureLikeCpp<
        'a,
        wow_persistence::GameEventConditionSaveLoadOutcomeLikeCpp,
    > {
        Box::pin(async move {
            self.calls.lock().unwrap().push("character-saves");
            if self.fail {
                wow_persistence::GameEventConditionSaveLoadOutcomeLikeCpp::Failed {
                    reason: "character failed".to_owned(),
                }
            } else {
                wow_persistence::GameEventConditionSaveLoadOutcomeLikeCpp::Loaded(Vec::new())
            }
        })
    }

    fn execute_mutation_like_cpp<'a>(
        &'a self,
        _mutation: wow_persistence::GameEventPersistenceMutationLikeCpp,
    ) -> wow_persistence::PersistenceFutureLikeCpp<
        'a,
        wow_persistence::GameEventPersistenceMutationOutcomeLikeCpp,
    > {
        Box::pin(async { wow_persistence::GameEventPersistenceMutationOutcomeLikeCpp::Applied })
    }
}
