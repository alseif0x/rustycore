//! MariaDB adapter for Rust's transitional on-demand gossip catalog reads.

use std::sync::Arc;

use anyhow::Result;
use wow_persistence::{
    GossipBroadcastTextLocaleRequestLikeCpp, GossipCatalogPersistencePortLikeCpp,
    GossipCatalogReadOutcomeLikeCpp, GossipCreatureMenuRequestLikeCpp,
    GossipMenuAddonPersistenceRowLikeCpp, GossipMenuCatalogRequestLikeCpp,
    GossipMenuOptionCatalogRowLikeCpp, GossipMenuOptionLocalePersistenceRowLikeCpp,
    GossipMenuPersistenceRowLikeCpp, GossipNpcTextCatalogRequestLikeCpp,
    GossipStartupCatalogLoadOutcomeLikeCpp, GossipStartupCatalogPersistencePortLikeCpp,
    PersistenceFutureLikeCpp, PointOfInterestLocalePersistenceRowLikeCpp,
    PointOfInterestPersistenceRowLikeCpp,
};

use crate::field_like_cpp::{FieldRowLikeCpp, NativeFieldLikeCpp};
use crate::result::collect_rows_like_cpp;
use crate::{HotfixDatabase, HotfixStatements, PreparedStatement, WorldDatabase, WorldStatements};

fn map_menu_row_like_cpp(row: &[NativeFieldLikeCpp]) -> Result<GossipMenuPersistenceRowLikeCpp> {
    Ok(GossipMenuPersistenceRowLikeCpp {
        menu_id: row.get_like_cpp(0, "gossip_menu.MenuID")?,
        text_id: row.get_like_cpp(1, "gossip_menu.TextID")?,
    })
}

fn map_menu_option_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<GossipMenuOptionCatalogRowLikeCpp> {
    Ok(GossipMenuOptionCatalogRowLikeCpp {
        menu_id: row.get_like_cpp(0, "gossip_menu_option.MenuID")?,
        gossip_option_id: row.get_like_cpp(1, "gossip_menu_option.GossipOptionID")?,
        option_id: row.get_like_cpp(2, "gossip_menu_option.OptionID")?,
        option_npc: row.get_like_cpp(3, "gossip_menu_option.OptionNpc")?,
        option_text: row.get_string_like_cpp(4, "gossip_menu_option.OptionText")?,
        option_broadcast_text_id: row
            .get_like_cpp(5, "gossip_menu_option.OptionBroadcastTextID")?,
        language: row.get_like_cpp(6, "gossip_menu_option.Language")?,
        flags: row.get_like_cpp(7, "gossip_menu_option.Flags")?,
        action_menu_id: row.get_like_cpp(8, "gossip_menu_option.ActionMenuID")?,
        action_poi_id: row.get_like_cpp(9, "gossip_menu_option.ActionPoiID")?,
        gossip_npc_option_id: row
            .get_nullable_like_cpp(10, "gossip_menu_option.GossipNpcOptionID")?,
        box_coded: row.get_like_cpp::<u8>(11, "gossip_menu_option.BoxCoded")? != 0,
        box_money: row.get_like_cpp(12, "gossip_menu_option.BoxMoney")?,
        box_text: row.get_string_like_cpp(13, "gossip_menu_option.BoxText")?,
        box_broadcast_text_id: row.get_like_cpp(14, "gossip_menu_option.BoxBroadcastTextID")?,
        spell_id: row.get_nullable_like_cpp(15, "gossip_menu_option.SpellID")?,
        override_icon_id: row.get_nullable_like_cpp(16, "gossip_menu_option.OverrideIconID")?,
    })
}

fn map_locale_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<GossipMenuOptionLocalePersistenceRowLikeCpp> {
    Ok(GossipMenuOptionLocalePersistenceRowLikeCpp {
        menu_id: row.get_like_cpp(0, "gossip_menu_option_locale.MenuID")?,
        option_id: row.get_like_cpp(1, "gossip_menu_option_locale.OptionID")?,
        locale: row.get_string_like_cpp(2, "gossip_menu_option_locale.Locale")?,
        option_text: row.get_string_like_cpp(3, "gossip_menu_option_locale.OptionText")?,
        box_text: row.get_string_like_cpp(4, "gossip_menu_option_locale.BoxText")?,
    })
}

fn map_addon_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<GossipMenuAddonPersistenceRowLikeCpp> {
    Ok(GossipMenuAddonPersistenceRowLikeCpp {
        menu_id: row.get_like_cpp(0, "gossip_menu_addon.MenuID")?,
        friendship_faction_id: row.get_like_cpp(1, "gossip_menu_addon.FriendshipFactionID")?,
    })
}

fn map_poi_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<PointOfInterestPersistenceRowLikeCpp> {
    Ok(PointOfInterestPersistenceRowLikeCpp {
        id: row.get_like_cpp(0, "points_of_interest.ID")?,
        position_x: row.get_like_cpp(1, "points_of_interest.PositionX")?,
        position_y: row.get_like_cpp(2, "points_of_interest.PositionY")?,
        position_z: row.get_like_cpp(3, "points_of_interest.PositionZ")?,
        icon: row.get_like_cpp(4, "points_of_interest.Icon")?,
        flags: row.get_like_cpp(5, "points_of_interest.Flags")?,
        importance: row.get_like_cpp(6, "points_of_interest.Importance")?,
        name: row.get_string_like_cpp(7, "points_of_interest.Name")?,
        wmo_group_id: row.get_like_cpp(8, "points_of_interest.WMOGroupID")?,
    })
}

fn map_poi_locale_row_like_cpp(
    row: &[NativeFieldLikeCpp],
) -> Result<PointOfInterestLocalePersistenceRowLikeCpp> {
    Ok(PointOfInterestLocalePersistenceRowLikeCpp {
        id: row.get_like_cpp(0, "points_of_interest_locale.ID")?,
        locale: row.get_string_like_cpp(1, "points_of_interest_locale.locale")?,
        name: row.get_string_like_cpp(2, "points_of_interest_locale.Name")?,
    })
}

async fn query_startup_rows_like_cpp<T>(
    db: &WorldDatabase,
    statement: WorldStatements,
    table: &str,
    decode: impl FnMut(&[NativeFieldLikeCpp]) -> Result<T>,
) -> Result<Vec<T>> {
    let result = db.query(&db.prepare(statement)).await?;
    collect_rows_like_cpp(result, table, decode)
}

fn classify_startup_rows_like_cpp<T>(
    result: Result<Vec<T>>,
) -> GossipStartupCatalogLoadOutcomeLikeCpp<T> {
    match result {
        Ok(rows) => GossipStartupCatalogLoadOutcomeLikeCpp::Loaded(rows),
        Err(error) => GossipStartupCatalogLoadOutcomeLikeCpp::Failed {
            reason: error.to_string(),
        },
    }
}

fn u32_statement_like_cpp(statement: WorldStatements, value: u32) -> PreparedStatement {
    let mut statement = PreparedStatement::for_statement(statement);
    statement.set_u32(0, value);
    statement
}

fn broadcast_text_locale_statement_like_cpp(
    broadcast_text_id: u32,
    locale: &str,
) -> PreparedStatement {
    let mut statement =
        PreparedStatement::for_statement(HotfixStatements::SEL_BROADCAST_TEXT_LOCALE_BY_ID);
    statement.set_u32(0, broadcast_text_id);
    statement.set_string(1, locale);
    statement
}

pub struct MariaDbGossipCatalogPersistenceAdapterLikeCpp {
    world_db: Arc<WorldDatabase>,
    hotfix_db: Option<Arc<HotfixDatabase>>,
}

impl MariaDbGossipCatalogPersistenceAdapterLikeCpp {
    pub fn new(world_db: Arc<WorldDatabase>) -> Self {
        Self {
            world_db,
            hotfix_db: None,
        }
    }

    #[must_use]
    pub fn with_hotfix_db(mut self, hotfix_db: Arc<HotfixDatabase>) -> Self {
        self.hotfix_db = Some(hotfix_db);
        self
    }
}

impl GossipStartupCatalogPersistencePortLikeCpp for MariaDbGossipCatalogPersistenceAdapterLikeCpp {
    fn load_menu_rows_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<
        '_,
        GossipStartupCatalogLoadOutcomeLikeCpp<GossipMenuPersistenceRowLikeCpp>,
    > {
        Box::pin(async move {
            classify_startup_rows_like_cpp(
                query_startup_rows_like_cpp(
                    &self.world_db,
                    WorldStatements::SEL_GOSSIP_MENUS,
                    "gossip_menu",
                    map_menu_row_like_cpp,
                )
                .await,
            )
        })
    }

    fn load_menu_option_rows_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<
        '_,
        GossipStartupCatalogLoadOutcomeLikeCpp<GossipMenuOptionCatalogRowLikeCpp>,
    > {
        Box::pin(async move {
            classify_startup_rows_like_cpp(
                query_startup_rows_like_cpp(
                    &self.world_db,
                    WorldStatements::SEL_GOSSIP_MENU_OPTIONS_ALL,
                    "gossip_menu_option",
                    map_menu_option_row_like_cpp,
                )
                .await,
            )
        })
    }

    fn load_menu_option_locale_rows_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<
        '_,
        GossipStartupCatalogLoadOutcomeLikeCpp<GossipMenuOptionLocalePersistenceRowLikeCpp>,
    > {
        Box::pin(async move {
            classify_startup_rows_like_cpp(
                query_startup_rows_like_cpp(
                    &self.world_db,
                    WorldStatements::SEL_GOSSIP_MENU_OPTION_LOCALES,
                    "gossip_menu_option_locale",
                    map_locale_row_like_cpp,
                )
                .await,
            )
        })
    }

    fn load_menu_addon_rows_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<
        '_,
        GossipStartupCatalogLoadOutcomeLikeCpp<GossipMenuAddonPersistenceRowLikeCpp>,
    > {
        Box::pin(async move {
            classify_startup_rows_like_cpp(
                query_startup_rows_like_cpp(
                    &self.world_db,
                    WorldStatements::SEL_GOSSIP_MENU_ADDON,
                    "gossip_menu_addon",
                    map_addon_row_like_cpp,
                )
                .await,
            )
        })
    }

    fn load_points_of_interest_rows_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<
        '_,
        GossipStartupCatalogLoadOutcomeLikeCpp<PointOfInterestPersistenceRowLikeCpp>,
    > {
        Box::pin(async move {
            classify_startup_rows_like_cpp(
                query_startup_rows_like_cpp(
                    &self.world_db,
                    WorldStatements::SEL_POINTS_OF_INTEREST,
                    "points_of_interest",
                    map_poi_row_like_cpp,
                )
                .await,
            )
        })
    }

    fn load_points_of_interest_locale_rows_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<
        '_,
        GossipStartupCatalogLoadOutcomeLikeCpp<PointOfInterestLocalePersistenceRowLikeCpp>,
    > {
        Box::pin(async move {
            classify_startup_rows_like_cpp(
                query_startup_rows_like_cpp(
                    &self.world_db,
                    WorldStatements::SEL_POINTS_OF_INTEREST_LOCALES,
                    "points_of_interest_locale",
                    map_poi_locale_row_like_cpp,
                )
                .await,
            )
        })
    }
}

impl GossipCatalogPersistencePortLikeCpp for MariaDbGossipCatalogPersistenceAdapterLikeCpp {
    fn load_creature_gossip_menu_id_like_cpp<'a>(
        &'a self,
        request: GossipCreatureMenuRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, GossipCatalogReadOutcomeLikeCpp<u32>> {
        Box::pin(async move {
            let result = match self
                .world_db
                .query(&u32_statement_like_cpp(
                    WorldStatements::SEL_CREATURE_GOSSIP_MENU,
                    request.creature_entry,
                ))
                .await
            {
                Ok(result) => result,
                Err(error) => {
                    return GossipCatalogReadOutcomeLikeCpp::Failed {
                        reason: error.to_string(),
                    };
                }
            };
            if result.is_empty() {
                return GossipCatalogReadOutcomeLikeCpp::Missing;
            }
            match result
                .native_row_like_cpp()
                .and_then(|row| row.get_like_cpp::<u32>(0, "creature_template.gossip_menu_id"))
            {
                Ok(menu_id) => GossipCatalogReadOutcomeLikeCpp::Found(menu_id),
                Err(error) => GossipCatalogReadOutcomeLikeCpp::Failed {
                    reason: error.to_string(),
                },
            }
        })
    }

    fn load_gossip_menu_text_ids_like_cpp<'a>(
        &'a self,
        request: GossipMenuCatalogRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, GossipCatalogReadOutcomeLikeCpp<Vec<u32>>> {
        Box::pin(async move {
            let result = match self
                .world_db
                .query(&u32_statement_like_cpp(
                    WorldStatements::SEL_GOSSIP_MENU_TEXTS,
                    request.menu_id,
                ))
                .await
            {
                Ok(result) => result,
                Err(error) => {
                    return GossipCatalogReadOutcomeLikeCpp::Failed {
                        reason: error.to_string(),
                    };
                }
            };
            if result.is_empty() {
                return GossipCatalogReadOutcomeLikeCpp::Missing;
            }
            match collect_rows_like_cpp(result, "gossip_menu", |row| {
                row.get_like_cpp::<u32>(0, "gossip_menu.TextID")
            }) {
                Ok(text_ids) => GossipCatalogReadOutcomeLikeCpp::Found(text_ids),
                Err(error) => GossipCatalogReadOutcomeLikeCpp::Failed {
                    reason: error.to_string(),
                },
            }
        })
    }

    fn load_npc_text_broadcast_id_like_cpp<'a>(
        &'a self,
        request: GossipNpcTextCatalogRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, GossipCatalogReadOutcomeLikeCpp<i32>> {
        Box::pin(async move {
            let result = match self
                .world_db
                .query(&u32_statement_like_cpp(
                    WorldStatements::SEL_NPC_TEXT,
                    request.npc_text_id,
                ))
                .await
            {
                Ok(result) => result,
                Err(error) => {
                    return GossipCatalogReadOutcomeLikeCpp::Failed {
                        reason: error.to_string(),
                    };
                }
            };
            if result.is_empty() {
                return GossipCatalogReadOutcomeLikeCpp::Missing;
            }
            match result
                .native_row_like_cpp()
                .and_then(|row| row.get_like_cpp::<i32>(0, "npc_text.BroadcastTextID0"))
            {
                Ok(broadcast_text_id) => GossipCatalogReadOutcomeLikeCpp::Found(broadcast_text_id),
                Err(error) => GossipCatalogReadOutcomeLikeCpp::Failed {
                    reason: error.to_string(),
                },
            }
        })
    }

    fn load_gossip_menu_options_like_cpp<'a>(
        &'a self,
        request: GossipMenuCatalogRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<
        'a,
        GossipCatalogReadOutcomeLikeCpp<Vec<GossipMenuOptionCatalogRowLikeCpp>>,
    > {
        Box::pin(async move {
            let result = match self
                .world_db
                .query(&u32_statement_like_cpp(
                    WorldStatements::SEL_GOSSIP_MENU_OPTIONS,
                    request.menu_id,
                ))
                .await
            {
                Ok(result) => result,
                Err(error) => {
                    return GossipCatalogReadOutcomeLikeCpp::Failed {
                        reason: error.to_string(),
                    };
                }
            };
            if result.is_empty() {
                return GossipCatalogReadOutcomeLikeCpp::Missing;
            }
            match collect_rows_like_cpp(result, "gossip_menu_option", map_menu_option_row_like_cpp)
            {
                Ok(options) => GossipCatalogReadOutcomeLikeCpp::Found(options),
                Err(error) => GossipCatalogReadOutcomeLikeCpp::Failed {
                    reason: error.to_string(),
                },
            }
        })
    }

    fn load_broadcast_text_locale_like_cpp<'a>(
        &'a self,
        request: GossipBroadcastTextLocaleRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, GossipCatalogReadOutcomeLikeCpp<String>> {
        Box::pin(async move {
            let Some(hotfix_db) = &self.hotfix_db else {
                return GossipCatalogReadOutcomeLikeCpp::Missing;
            };
            let result = match hotfix_db
                .query(&broadcast_text_locale_statement_like_cpp(
                    request.broadcast_text_id,
                    &request.locale,
                ))
                .await
            {
                Ok(result) => result,
                Err(error) => {
                    return GossipCatalogReadOutcomeLikeCpp::Failed {
                        reason: error.to_string(),
                    };
                }
            };
            if result.is_empty() {
                return GossipCatalogReadOutcomeLikeCpp::Missing;
            }
            match result
                .native_row_like_cpp()
                .and_then(|row| row.get_string_like_cpp(0, "broadcast_text_locale.Text_lang"))
            {
                Ok(text) => GossipCatalogReadOutcomeLikeCpp::Found(text),
                Err(error) => GossipCatalogReadOutcomeLikeCpp::Failed {
                    reason: error.to_string(),
                },
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SqlParam, StatementDef};

    #[test]
    fn gossip_catalog_statements_preserve_identity_and_binds() {
        let creature =
            u32_statement_like_cpp(WorldStatements::SEL_CREATURE_GOSSIP_MENU, 0x0102_0304);
        assert_eq!(
            creature.sql(),
            WorldStatements::SEL_CREATURE_GOSSIP_MENU.sql()
        );
        assert_eq!(creature.params(), [SqlParam::U32(0x0102_0304)]);

        let texts = u32_statement_like_cpp(WorldStatements::SEL_GOSSIP_MENU_TEXTS, 41);
        assert_eq!(texts.sql(), WorldStatements::SEL_GOSSIP_MENU_TEXTS.sql());
        assert_eq!(texts.params(), [SqlParam::U32(41)]);

        let npc_text = u32_statement_like_cpp(WorldStatements::SEL_NPC_TEXT, 42);
        assert_eq!(npc_text.sql(), WorldStatements::SEL_NPC_TEXT.sql());
        assert_eq!(npc_text.params(), [SqlParam::U32(42)]);

        let options = u32_statement_like_cpp(WorldStatements::SEL_GOSSIP_MENU_OPTIONS, 43);
        assert_eq!(
            options.sql(),
            WorldStatements::SEL_GOSSIP_MENU_OPTIONS.sql()
        );
        assert_eq!(options.params(), [SqlParam::U32(43)]);

        let locale = broadcast_text_locale_statement_like_cpp(44, "esES");
        assert_eq!(
            locale.sql(),
            HotfixStatements::SEL_BROADCAST_TEXT_LOCALE_BY_ID.sql()
        );
        assert!(
            !locale.sql().to_ascii_lowercase().contains("hotfixes."),
            "{}",
            locale.sql()
        );
        assert_eq!(
            locale.params(),
            [SqlParam::U32(44), SqlParam::String("esES".to_owned())]
        );

        assert_eq!(
            WorldStatements::SEL_GOSSIP_MENUS.sql(),
            "SELECT MenuID, TextID FROM gossip_menu"
        );
        assert!(
            WorldStatements::SEL_GOSSIP_MENU_OPTIONS_ALL
                .sql()
                .ends_with("FROM gossip_menu_option ORDER BY MenuID, OptionID")
        );
        assert_eq!(
            WorldStatements::SEL_GOSSIP_MENU_OPTION_LOCALES.sql(),
            "SELECT MenuID, OptionID, Locale, OptionText, BoxText FROM gossip_menu_option_locale"
        );
        assert_eq!(
            WorldStatements::SEL_GOSSIP_MENU_ADDON.sql(),
            "SELECT MenuID, FriendshipFactionID FROM gossip_menu_addon"
        );
    }

    #[test]
    fn startup_rows_preserve_all_consumed_fields_widths_and_nulls() {
        use NativeFieldLikeCpp as Native;

        assert_eq!(
            map_menu_row_like_cpp(&[Native::UInt32(7), Native::UInt32(9)]).unwrap(),
            GossipMenuPersistenceRowLikeCpp {
                menu_id: 7,
                text_id: 9,
            }
        );
        assert_eq!(
            map_addon_row_like_cpp(&[Native::UInt32(7), Native::Int32(-11)]).unwrap(),
            GossipMenuAddonPersistenceRowLikeCpp {
                menu_id: 7,
                friendship_faction_id: -11,
            }
        );

        let option = map_menu_option_row_like_cpp(&[
            Native::UInt32(1),
            Native::Int32(-2),
            Native::UInt32(3),
            Native::UInt8(4),
            Native::Text("option".to_owned()),
            Native::UInt32(5),
            Native::UInt32(6),
            Native::Int32(-7),
            Native::UInt32(8),
            Native::UInt32(9),
            Native::Null,
            Native::UInt8(1),
            Native::UInt32(10),
            Native::Text("box".to_owned()),
            Native::UInt32(11),
            Native::Int32(-12),
            Native::Int32(13),
        ])
        .unwrap();
        assert_eq!(
            option,
            GossipMenuOptionCatalogRowLikeCpp {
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
                gossip_npc_option_id: None,
                box_coded: true,
                box_money: 10,
                box_text: "box".to_owned(),
                box_broadcast_text_id: 11,
                spell_id: Some(-12),
                override_icon_id: Some(13),
            }
        );

        assert!(
            map_menu_row_like_cpp(&[Native::UInt64(u64::from(u32::MAX) + 1), Native::UInt32(0)])
                .is_err()
        );
        assert!(
            map_menu_option_row_like_cpp(&[
                Native::UInt32(1),
                Native::Int32(2),
                Native::UInt32(3),
                Native::UInt16(256),
                Native::Null,
                Native::UInt32(0),
                Native::UInt32(0),
                Native::Int32(0),
                Native::UInt32(0),
                Native::UInt32(0),
                Native::Null,
                Native::UInt8(0),
                Native::UInt32(0),
                Native::Null,
                Native::UInt32(0),
                Native::Null,
                Native::Null,
            ])
            .is_err()
        );
    }
}
