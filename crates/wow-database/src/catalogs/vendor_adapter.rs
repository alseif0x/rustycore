//! MariaDB adapter for C++ vendor interaction catalog reads.

use std::sync::Arc;

use anyhow::Result;
use wow_persistence::{
    PersistenceFutureLikeCpp, VendorCatalogOutcomeLikeCpp, VendorCatalogPersistencePortLikeCpp,
    VendorCatalogRowLikeCpp,
};

use crate::field_like_cpp::{FieldRowLikeCpp, NativeFieldLikeCpp};
use crate::result::collect_rows_like_cpp;
use crate::{HotfixDatabase, HotfixStatements, PreparedStatement, WorldDatabase, WorldStatements};

fn vendor_rows_statement_like_cpp(root_entry: u32, vendor_entry: u32) -> PreparedStatement {
    let mut statement = PreparedStatement::for_statement(WorldStatements::SEL_VENDOR_ITEMS);
    statement.set_u32(0, root_entry);
    statement.set_u32(1, vendor_entry);
    statement
}

fn map_vendor_item_row_like_cpp(row: &[NativeFieldLikeCpp]) -> Result<VendorCatalogRowLikeCpp> {
    Ok(VendorCatalogRowLikeCpp {
        item_id: row.get_like_cpp(0, "npc_vendor.item")?,
        max_count: row.get_like_cpp(1, "npc_vendor.maxcount")?,
        extended_cost: row.get_like_cpp(2, "npc_vendor.ExtendedCost")?,
        item_type: row.get_like_cpp(3, "npc_vendor.type")?,
        buy_price: 0,
        max_durability: 0,
        buy_count: 1,
        do_not_filter: row.get_like_cpp::<u8>(5, "npc_vendor.IgnoreFiltering")? != 0,
        incr_time: row.get_like_cpp(6, "npc_vendor.incrtime")?,
        player_condition_id: row.get_like_cpp(7, "npc_vendor.PlayerConditionID")?,
        has_vendor_conditions: row.get_bool_like_cpp(8, "npc_vendor.HasVendorConditions")?,
    })
}

fn map_single_u32_like_cpp(row: &[NativeFieldLikeCpp], field: &str) -> Result<u32> {
    row.get_like_cpp(0, field)
}

fn map_single_u64_like_cpp(row: &[NativeFieldLikeCpp], field: &str) -> Result<u64> {
    row.get_like_cpp(0, field)
}

pub struct MariaDbVendorCatalogPersistenceAdapterLikeCpp {
    world_db: Arc<WorldDatabase>,
    hotfix_db: Option<Arc<HotfixDatabase>>,
}

impl MariaDbVendorCatalogPersistenceAdapterLikeCpp {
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

fn decode_single_column_outcome_like_cpp<T>(result: Result<T>) -> VendorCatalogOutcomeLikeCpp<T> {
    match result {
        Ok(value) => VendorCatalogOutcomeLikeCpp::Loaded(value),
        Err(error) => VendorCatalogOutcomeLikeCpp::Failed {
            reason: error.to_string(),
        },
    }
}

impl VendorCatalogPersistencePortLikeCpp for MariaDbVendorCatalogPersistenceAdapterLikeCpp {
    fn load_vendor_rows_like_cpp(
        &self,
        root_entry: u32,
        vendor_entry: u32,
    ) -> PersistenceFutureLikeCpp<'_, VendorCatalogOutcomeLikeCpp<Vec<VendorCatalogRowLikeCpp>>>
    {
        Box::pin(async move {
            let statement = vendor_rows_statement_like_cpp(root_entry, vendor_entry);
            let result = match self.world_db.query(&statement).await {
                Ok(result) => result,
                Err(error) => {
                    return VendorCatalogOutcomeLikeCpp::Failed {
                        reason: error.to_string(),
                    };
                }
            };
            match collect_rows_like_cpp(result, "npc_vendor", map_vendor_item_row_like_cpp) {
                Ok(rows) => VendorCatalogOutcomeLikeCpp::Loaded(rows),
                Err(error) => VendorCatalogOutcomeLikeCpp::Failed {
                    reason: error.to_string(),
                },
            }
        })
    }

    fn load_creature_entry_by_spawn_like_cpp(
        &self,
        spawn_guid: u64,
    ) -> PersistenceFutureLikeCpp<'_, VendorCatalogOutcomeLikeCpp<u32>> {
        Box::pin(async move {
            let mut statement = self
                .world_db
                .prepare(WorldStatements::SEL_CREATURE_ENTRY_BY_GUID);
            statement.set_u64(0, spawn_guid);
            match self.world_db.query(&statement).await {
                Ok(result) if result.is_empty() => VendorCatalogOutcomeLikeCpp::Missing,
                Ok(result) => decode_single_column_outcome_like_cpp(
                    result
                        .native_row_like_cpp()
                        .and_then(|row| map_single_u32_like_cpp(&row, "creature.id")),
                ),
                Err(error) => VendorCatalogOutcomeLikeCpp::Failed {
                    reason: error.to_string(),
                },
            }
        })
    }

    fn load_item_sell_price_like_cpp(
        &self,
        item_entry: u32,
    ) -> PersistenceFutureLikeCpp<'_, VendorCatalogOutcomeLikeCpp<u64>> {
        Box::pin(async move {
            let Some(hotfix_db) = &self.hotfix_db else {
                return VendorCatalogOutcomeLikeCpp::Missing;
            };
            let mut statement = hotfix_db.prepare(HotfixStatements::SEL_ITEM_SELL_PRICE);
            statement.set_u32(0, item_entry);
            match hotfix_db.query(&statement).await {
                Ok(result) if result.is_empty() => VendorCatalogOutcomeLikeCpp::Missing,
                Ok(result) => decode_single_column_outcome_like_cpp(
                    result
                        .native_row_like_cpp()
                        .and_then(|row| map_single_u64_like_cpp(&row, "item_sparse.SellPrice")),
                ),
                Err(error) => VendorCatalogOutcomeLikeCpp::Failed {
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

    /// #1429: the effective ItemSparse record is the last row C++
    /// `DB2StorageBase::LoadFromDB` loads (official, then custom), and the
    /// unsigned price must reach the u64 reader without a DECIMAL widening or
    /// a hardcoded `hotfixes.` cross-schema prefix.
    #[test]
    fn item_sell_price_reads_effective_hotfix_row_as_unsigned_like_cpp() {
        let sql = HotfixStatements::SEL_ITEM_SELL_PRICE.sql();
        assert!(!sql.contains("COALESCE"), "{sql}");
        assert!(!sql.to_ascii_lowercase().contains("hotfixes."), "{sql}");
        assert!(sql.starts_with("SELECT SellPrice FROM item_sparse WHERE ID = ?"));
        assert!(
            sql.ends_with("ORDER BY (VerifiedBuild > 0) ASC, VerifiedBuild DESC LIMIT 1"),
            "{sql}"
        );
        let vendor_sql = WorldStatements::SEL_VENDOR_ITEMS.sql();
        assert!(!vendor_sql.contains("COALESCE"), "{vendor_sql}");
        assert!(
            !vendor_sql.to_ascii_lowercase().contains("hotfixes."),
            "{vendor_sql}"
        );
        assert!(!vendor_sql.contains("item_sparse"), "{vendor_sql}");
    }

    #[test]
    fn vendor_expansion_preserves_root_then_reference_bind_order_like_cpp() {
        let statement = vendor_rows_statement_like_cpp(2456, 9000);
        assert_eq!(statement.sql(), WorldStatements::SEL_VENDOR_ITEMS.sql());
        assert_eq!(
            statement.params(),
            [SqlParam::U32(2456), SqlParam::U32(9000)]
        );
    }

    #[test]
    fn vendor_row_mapper_handles_negative_reference_null_item_sparse_and_fails_closed() {
        use NativeFieldLikeCpp as Native;

        // Negative vendor template reference yields BuyPrice=0, MaxDurability=0, VendorStackCount=1
        // (ItemSparse fields are resolved from ItemStatsStore / HotfixDatabase).
        let reference_row = map_vendor_item_row_like_cpp(&[
            Native::Int32(-34040),
            Native::UInt32(0),
            Native::UInt32(0),
            Native::UInt8(1),
            Native::Int16(0),
            Native::UInt8(0),
            Native::UInt32(0),
            Native::UInt32(0),
            Native::Int64(0),
        ])
        .unwrap();
        assert_eq!(reference_row.item_id, -34040);
        assert_eq!(reference_row.buy_price, 0);
        assert_eq!(reference_row.max_durability, 0);
        assert_eq!(reference_row.buy_count, 1);
        assert!(!reference_row.has_vendor_conditions);

        // Present npc_vendor row with EXISTS=1; item pricing/durability/stack defaults defer to ItemStatsStore.
        let item_row = map_vendor_item_row_like_cpp(&[
            Native::Int32(2589),
            Native::UInt32(5),
            Native::UInt32(10),
            Native::UInt8(1),
            Native::Int16(2),
            Native::UInt8(1),
            Native::UInt32(3600),
            Native::UInt32(77),
            Native::Int64(1),
        ])
        .unwrap();
        assert_eq!(item_row.item_id, 2589);
        assert_eq!(item_row.max_count, 5);
        assert_eq!(item_row.extended_cost, 10);
        assert_eq!(item_row.buy_price, 0);
        assert_eq!(item_row.max_durability, 0);
        assert_eq!(item_row.buy_count, 1);
        assert_eq!(item_row.incr_time, 3600);
        assert_eq!(item_row.player_condition_id, 77);
        assert!(item_row.do_not_filter);
        assert!(item_row.has_vendor_conditions);

        // Widened NEWDECIMAL column fails closed instead of silently becoming 0.
        assert!(
            map_vendor_item_row_like_cpp(&[
                Native::Int32(2589),
                Native::UInt32(0),
                Native::Unsupported("NEWDECIMAL".into()),
                Native::UInt8(1),
                Native::Int16(0),
                Native::UInt8(0),
                Native::UInt32(0),
                Native::UInt32(0),
                Native::Int64(0),
            ])
            .is_err()
        );
    }

    #[test]
    fn decode_failure_on_present_sell_price_row_maps_to_failed_not_missing() {
        use NativeFieldLikeCpp as Native;

        assert_eq!(
            decode_single_column_outcome_like_cpp(map_single_u64_like_cpp(
                &[Native::UInt32(250)],
                "item_sparse.SellPrice",
            )),
            VendorCatalogOutcomeLikeCpp::Loaded(250)
        );
        assert!(matches!(
            decode_single_column_outcome_like_cpp(map_single_u64_like_cpp(
                &[Native::Unsupported("NEWDECIMAL".into())],
                "item_sparse.SellPrice",
            )),
            VendorCatalogOutcomeLikeCpp::Failed { reason }
                if reason.contains("item_sparse.SellPrice")
        ));
    }
}
