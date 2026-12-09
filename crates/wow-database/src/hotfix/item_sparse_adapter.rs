//! MariaDB adapter for C++ `ItemSparse` sell-price Hotfix overlays.

use std::sync::Arc;

use anyhow::{Context, Result};
use wow_persistence::{
    ItemSparseSellPriceHotfixLoadOutcomeLikeCpp, ItemSparseSellPriceHotfixPersistencePortLikeCpp,
    ItemSparseSellPriceHotfixRowLikeCpp, ItemSparseSellPriceHotfixRowsLikeCpp,
    PersistenceFutureLikeCpp,
};

use crate::field_like_cpp::{FieldRowLikeCpp, NativeFieldLikeCpp};
use crate::{HotfixDatabase, HotfixStatements};

const OFFICIAL_THEN_CUSTOM_LIKE_CPP: [bool; 2] = [true, false];

fn item_sparse_sell_price_row(
    native: &[NativeFieldLikeCpp],
    row_index: usize,
) -> Result<ItemSparseSellPriceHotfixRowLikeCpp> {
    let context = format!("item_sparse row {row_index}");
    Ok(ItemSparseSellPriceHotfixRowLikeCpp {
        id: native
            .get_like_cpp::<u32>(0, "ItemSparse.ID")
            .with_context(|| context.clone())?,
        sell_price: native
            .get_like_cpp::<u32>(1, "ItemSparse.SellPrice")
            .with_context(|| context)?,
    })
}

fn classify_item_sparse_sell_price_rows(
    result: Result<ItemSparseSellPriceHotfixRowsLikeCpp>,
) -> ItemSparseSellPriceHotfixLoadOutcomeLikeCpp {
    match result {
        Ok(rows) => ItemSparseSellPriceHotfixLoadOutcomeLikeCpp::Loaded(rows),
        Err(error) => ItemSparseSellPriceHotfixLoadOutcomeLikeCpp::Failed {
            reason: format!("{error:#}"),
        },
    }
}

pub struct MariaDbItemSparseSellPriceHotfixPersistenceAdapterLikeCpp {
    hotfix_db: Arc<HotfixDatabase>,
}

impl MariaDbItemSparseSellPriceHotfixPersistenceAdapterLikeCpp {
    pub fn new(hotfix_db: Arc<HotfixDatabase>) -> Self {
        Self { hotfix_db }
    }
}

impl ItemSparseSellPriceHotfixPersistencePortLikeCpp
    for MariaDbItemSparseSellPriceHotfixPersistenceAdapterLikeCpp
{
    fn load_item_sparse_sell_price_hotfix_rows_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, ItemSparseSellPriceHotfixLoadOutcomeLikeCpp> {
        Box::pin(async move {
            let result = async {
                let mut batches = [Vec::new(), Vec::new()];
                for (batch_index, official) in OFFICIAL_THEN_CUSTOM_LIKE_CPP.into_iter().enumerate()
                {
                    let mut statement = self
                        .hotfix_db
                        .prepare(HotfixStatements::SEL_ITEM_SPARSE_SELL_PRICE);
                    statement.set_bool(0, official);
                    let mut rows = self
                        .hotfix_db
                        .query(&statement)
                        .await
                        .with_context(|| format!("query item_sparse official={official}"))?;
                    if rows.is_empty() {
                        continue;
                    }
                    let mut row_index = 0;
                    loop {
                        let native = rows.native_row_like_cpp().with_context(|| {
                            format!("item_sparse row {row_index} native fields")
                        })?;
                        batches[batch_index].push(
                            item_sparse_sell_price_row(&native, row_index)
                                .with_context(|| format!("item_sparse official={official}"))?,
                        );
                        row_index += 1;
                        if !rows.next_row() {
                            break;
                        }
                    }
                }
                let [official, custom] = batches;
                Ok::<_, anyhow::Error>(ItemSparseSellPriceHotfixRowsLikeCpp { official, custom })
            }
            .await;

            classify_item_sparse_sell_price_rows(result)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn item_sparse_sell_price_row_reads_unsigned_id_and_price_like_cpp() {
        let row = [
            NativeFieldLikeCpp::UInt32(2589),
            NativeFieldLikeCpp::UInt32(125),
        ];
        assert_eq!(
            item_sparse_sell_price_row(&row, 0).unwrap(),
            ItemSparseSellPriceHotfixRowLikeCpp {
                id: 2589,
                sell_price: 125,
            }
        );
    }

    #[test]
    fn item_sparse_sell_price_row_fails_closed_on_unexpected_column_type() {
        let row = [
            NativeFieldLikeCpp::UInt32(2589),
            NativeFieldLikeCpp::Unsupported("DECIMAL".into()),
        ];
        let error = item_sparse_sell_price_row(&row, 0).unwrap_err();
        assert!(
            format!("{error:#}").contains("ItemSparse.SellPrice"),
            "{error:#}"
        );
    }
}
