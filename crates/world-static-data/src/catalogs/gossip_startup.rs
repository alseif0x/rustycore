//! Composition boundary for the represented startup gossip catalogs.

use std::sync::Arc;

use anyhow::{Context, Result, bail};
use wow_persistence::{
    GossipMenuOptionCatalogRowLikeCpp, GossipStartupCatalogLoadOutcomeLikeCpp,
    GossipStartupCatalogPersistencePortLikeCpp,
};

fn loaded_rows_like_cpp<T>(outcome: GossipStartupCatalogLoadOutcomeLikeCpp<T>) -> Result<Vec<T>> {
    match outcome {
        GossipStartupCatalogLoadOutcomeLikeCpp::Loaded(rows) => Ok(rows),
        GossipStartupCatalogLoadOutcomeLikeCpp::Failed { reason } => bail!(reason),
    }
}

fn menu_item_like_cpp(row: GossipMenuOptionCatalogRowLikeCpp) -> wow_data::GossipMenuItem {
    wow_data::GossipMenuItem {
        menu_id: row.menu_id,
        gossip_option_id: row.gossip_option_id,
        order_index: row.option_id,
        option_npc: row.option_npc,
        option_text: row.option_text,
        option_broadcast_text_id: row.option_broadcast_text_id,
        language: row.language,
        flags: row.flags,
        action_menu_id: row.action_menu_id,
        action_poi_id: row.action_poi_id,
        gossip_npc_option_id: row.gossip_npc_option_id,
        box_coded: row.box_coded,
        box_money: row.box_money,
        box_text: row.box_text,
        box_broadcast_text_id: row.box_broadcast_text_id,
        spell_id: row.spell_id,
        override_icon_id: row.override_icon_id,
        conditions: wow_data::ConditionsReference::default(),
    }
}

pub async fn load_gossip_startup_catalog_like_cpp(
    persistence: &dyn GossipStartupCatalogPersistencePortLikeCpp,
) -> Result<(wow_data::GossipStore, wow_data::GossipLoadReport)> {
    // Preserve Rust's existing production sequence. C++ loads the locale rows
    // in an earlier localization phase; reconciling that drift is behavior
    // work, not part of this persistence-boundary move.
    let menus = loaded_rows_like_cpp(persistence.load_menu_rows_like_cpp().await)
        .context("Failed to load C++ gossip_menu rows")?;
    let options = loaded_rows_like_cpp(persistence.load_menu_option_rows_like_cpp().await)
        .context("Failed to load C++ gossip_menu_option rows")?;
    let locales = loaded_rows_like_cpp(persistence.load_menu_option_locale_rows_like_cpp().await)
        .context("Failed to load C++ gossip_menu_option locale rows")?;
    let addons = loaded_rows_like_cpp(persistence.load_menu_addon_rows_like_cpp().await)
        .context("Failed to load C++ gossip_menu_addon rows")?;
    let poi_rows = loaded_rows_like_cpp(persistence.load_points_of_interest_rows_like_cpp().await)
        .context("Failed to load C++ points_of_interest rows")?;
    let poi_locale_rows = loaded_rows_like_cpp(
        persistence
            .load_points_of_interest_locale_rows_like_cpp()
            .await,
    )
    .context("Failed to load C++ points_of_interest_locale rows")?;

    let (mut store, mut report) = wow_data::GossipStore::from_rows_like_cpp(
        menus.into_iter().map(|row| wow_data::GossipMenuRowLikeCpp {
            menu_id: row.menu_id,
            text_id: row.text_id,
        }),
        options.into_iter().map(menu_item_like_cpp),
        locales
            .into_iter()
            .map(|row| wow_data::GossipMenuItemsLocaleRowLikeCpp {
                menu_id: row.menu_id,
                option_id: row.option_id,
                locale: row.locale,
                option_text: row.option_text,
                box_text: row.box_text,
            }),
        addons
            .into_iter()
            .map(|row| wow_data::GossipMenuAddonRowLikeCpp {
                menu_id: row.menu_id,
                friendship_faction_id: row.friendship_faction_id,
            }),
    );

    let poi_outcome = wow_data::PointOfInterestStoreLikeCpp::from_rows_like_cpp(
        poi_rows
            .into_iter()
            .map(|row| wow_data::PointOfInterestRowLikeCpp {
                id: row.id,
                position_x: row.position_x,
                position_y: row.position_y,
                position_z: row.position_z,
                icon: row.icon,
                flags: row.flags,
                importance: row.importance,
                name: row.name,
                wmo_group_id: row.wmo_group_id,
            }),
    );
    let poi_locales = wow_data::PointOfInterestLocaleStoreLikeCpp::from_rows_like_cpp(
        poi_locale_rows
            .into_iter()
            .map(|row| wow_data::PointOfInterestLocaleRowLikeCpp {
                id: row.id,
                locale: row.locale,
                name: row.name,
            }),
    );
    report.point_of_interest_rows = poi_outcome.report.loaded_rows;
    report.point_of_interest_locale_rows = poi_locales.len();
    store.set_points_of_interest_like_cpp(poi_outcome.store, poi_locales);
    if store.point_of_interest_count() > 0 {
        wow_data::install_global_poi_catalog_like_cpp(Arc::new(
            store.point_of_interest_catalog_like_cpp(),
        ));
    }

    Ok((store, report))
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use wow_persistence::{
        GossipMenuAddonPersistenceRowLikeCpp, GossipMenuOptionLocalePersistenceRowLikeCpp,
        GossipMenuPersistenceRowLikeCpp, PersistenceFutureLikeCpp,
    };

    struct RecordingPort {
        calls: Mutex<Vec<&'static str>>,
        fail_at: Option<&'static str>,
    }

    impl RecordingPort {
        fn outcome<T>(&self, stage: &'static str) -> GossipStartupCatalogLoadOutcomeLikeCpp<T> {
            self.calls.lock().unwrap().push(stage);
            if self.fail_at == Some(stage) {
                GossipStartupCatalogLoadOutcomeLikeCpp::Failed {
                    reason: format!("{stage} failed"),
                }
            } else {
                GossipStartupCatalogLoadOutcomeLikeCpp::Loaded(Vec::new())
            }
        }
    }

    impl GossipStartupCatalogPersistencePortLikeCpp for RecordingPort {
        fn load_menu_rows_like_cpp(
            &self,
        ) -> PersistenceFutureLikeCpp<
            '_,
            GossipStartupCatalogLoadOutcomeLikeCpp<GossipMenuPersistenceRowLikeCpp>,
        > {
            Box::pin(async { self.outcome("menus") })
        }

        fn load_menu_option_rows_like_cpp(
            &self,
        ) -> PersistenceFutureLikeCpp<
            '_,
            GossipStartupCatalogLoadOutcomeLikeCpp<GossipMenuOptionCatalogRowLikeCpp>,
        > {
            Box::pin(async { self.outcome("options") })
        }

        fn load_menu_option_locale_rows_like_cpp(
            &self,
        ) -> PersistenceFutureLikeCpp<
            '_,
            GossipStartupCatalogLoadOutcomeLikeCpp<GossipMenuOptionLocalePersistenceRowLikeCpp>,
        > {
            Box::pin(async { self.outcome("locales") })
        }

        fn load_menu_addon_rows_like_cpp(
            &self,
        ) -> PersistenceFutureLikeCpp<
            '_,
            GossipStartupCatalogLoadOutcomeLikeCpp<GossipMenuAddonPersistenceRowLikeCpp>,
        > {
            Box::pin(async { self.outcome("addons") })
        }
    }

    #[tokio::test]
    async fn empty_success_keeps_the_existing_four_stage_order() {
        let port = RecordingPort {
            calls: Mutex::new(Vec::new()),
            fail_at: None,
        };

        let (store, report) = load_gossip_startup_catalog_like_cpp(&port).await.unwrap();

        assert_eq!(
            *port.calls.lock().unwrap(),
            ["menus", "options", "locales", "addons"]
        );
        assert_eq!(store.menu_row_count(), 0);
        assert_eq!(report, wow_data::GossipLoadReport::default());
    }

    #[tokio::test]
    async fn first_failure_stops_later_reads_before_publication() {
        let port = RecordingPort {
            calls: Mutex::new(Vec::new()),
            fail_at: Some("options"),
        };

        let error = load_gossip_startup_catalog_like_cpp(&port)
            .await
            .unwrap_err();

        assert_eq!(*port.calls.lock().unwrap(), ["menus", "options"]);
        assert!(error.to_string().contains("gossip_menu_option"));
    }

    #[test]
    fn typed_option_preserves_every_consumed_domain_field() {
        let item = menu_item_like_cpp(GossipMenuOptionCatalogRowLikeCpp {
            menu_id: 1,
            gossip_option_id: -2,
            option_id: 3,
            option_npc: 4,
            option_text: "option".to_owned(),
            option_broadcast_text_id: 5,
            language: 6,
            flags: -7,
            action_menu_id: 8,
            action_poi_id: 9,
            gossip_npc_option_id: Some(-10),
            box_coded: true,
            box_money: 11,
            box_text: "box".to_owned(),
            box_broadcast_text_id: 12,
            spell_id: Some(-13),
            override_icon_id: Some(14),
        });

        assert_eq!(item.menu_id, 1);
        assert_eq!(item.gossip_option_id, -2);
        assert_eq!(item.order_index, 3);
        assert_eq!(item.option_npc, 4);
        assert_eq!(item.option_text, "option");
        assert_eq!(item.option_broadcast_text_id, 5);
        assert_eq!(item.language, 6);
        assert_eq!(item.flags, -7);
        assert_eq!(item.action_menu_id, 8);
        assert_eq!(item.action_poi_id, 9);
        assert_eq!(item.gossip_npc_option_id, Some(-10));
        assert!(item.box_coded);
        assert_eq!(item.box_money, 11);
        assert_eq!(item.box_text, "box");
        assert_eq!(item.box_broadcast_text_id, 12);
        assert_eq!(item.spell_id, Some(-13));
        assert_eq!(item.override_icon_id, Some(14));
    }

    #[tokio::test]
    async fn startup_loads_points_of_interest_and_locales_and_publishes_global_catalog() {
        use wow_persistence::{
            PointOfInterestLocalePersistenceRowLikeCpp, PointOfInterestPersistenceRowLikeCpp,
        };

        struct PoiPort;
        impl GossipStartupCatalogPersistencePortLikeCpp for PoiPort {
            fn load_menu_rows_like_cpp(
                &self,
            ) -> PersistenceFutureLikeCpp<
                '_,
                GossipStartupCatalogLoadOutcomeLikeCpp<GossipMenuPersistenceRowLikeCpp>,
            > {
                Box::pin(async { GossipStartupCatalogLoadOutcomeLikeCpp::Loaded(Vec::new()) })
            }
            fn load_menu_option_rows_like_cpp(
                &self,
            ) -> PersistenceFutureLikeCpp<
                '_,
                GossipStartupCatalogLoadOutcomeLikeCpp<GossipMenuOptionCatalogRowLikeCpp>,
            > {
                Box::pin(async { GossipStartupCatalogLoadOutcomeLikeCpp::Loaded(Vec::new()) })
            }
            fn load_menu_option_locale_rows_like_cpp(
                &self,
            ) -> PersistenceFutureLikeCpp<
                '_,
                GossipStartupCatalogLoadOutcomeLikeCpp<GossipMenuOptionLocalePersistenceRowLikeCpp>,
            > {
                Box::pin(async { GossipStartupCatalogLoadOutcomeLikeCpp::Loaded(Vec::new()) })
            }
            fn load_menu_addon_rows_like_cpp(
                &self,
            ) -> PersistenceFutureLikeCpp<
                '_,
                GossipStartupCatalogLoadOutcomeLikeCpp<GossipMenuAddonPersistenceRowLikeCpp>,
            > {
                Box::pin(async { GossipStartupCatalogLoadOutcomeLikeCpp::Loaded(Vec::new()) })
            }
            fn load_points_of_interest_rows_like_cpp(
                &self,
            ) -> PersistenceFutureLikeCpp<
                '_,
                GossipStartupCatalogLoadOutcomeLikeCpp<PointOfInterestPersistenceRowLikeCpp>,
            > {
                Box::pin(async {
                    GossipStartupCatalogLoadOutcomeLikeCpp::Loaded(vec![
                        PointOfInterestPersistenceRowLikeCpp {
                            id: 77,
                            position_x: -8812.5,
                            position_y: 659.25,
                            position_z: 95.5,
                            icon: 7,
                            flags: 99,
                            importance: 0,
                            name: "Stormwind Auction House".to_owned(),
                            wmo_group_id: -1,
                        },
                        PointOfInterestPersistenceRowLikeCpp {
                            id: 78,
                            position_x: f32::NAN,
                            position_y: 0.0,
                            position_z: 0.0,
                            icon: 7,
                            flags: 0,
                            importance: 0,
                            name: "Invalid POI".to_owned(),
                            wmo_group_id: 0,
                        },
                    ])
                })
            }
            fn load_points_of_interest_locale_rows_like_cpp(
                &self,
            ) -> PersistenceFutureLikeCpp<
                '_,
                GossipStartupCatalogLoadOutcomeLikeCpp<PointOfInterestLocalePersistenceRowLikeCpp>,
            > {
                Box::pin(async {
                    GossipStartupCatalogLoadOutcomeLikeCpp::Loaded(vec![
                        PointOfInterestLocalePersistenceRowLikeCpp {
                            id: 77,
                            locale: "esES".to_owned(),
                            name: "Casa de Subastas de Ventormenta".to_owned(),
                        },
                    ])
                })
            }
        }

        let (store, report) = load_gossip_startup_catalog_like_cpp(&PoiPort)
            .await
            .expect("load startup gossip + POI");
        assert_eq!(report.point_of_interest_rows, 1);
        assert_eq!(report.point_of_interest_locale_rows, 1);
        assert_eq!(store.point_of_interest_count(), 1);
        assert!(store.point_of_interest_like_cpp(78).is_none());
        let global = wow_data::global_poi_catalog_like_cpp().expect("global POI published");
        let (poi, es_name) = global
            .resolve_localized_poi_like_cpp(77, "esES")
            .expect("localized POI 77");
        assert_eq!(poi.id, 77);
        assert_eq!(es_name, "Casa de Subastas de Ventormenta");
    }
}
