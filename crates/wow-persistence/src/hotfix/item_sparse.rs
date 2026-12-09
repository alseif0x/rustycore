//! SQLx-free Hotfix contract for effective `ItemSparse` sell-price overlays.

use crate::PersistenceFutureLikeCpp;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemSparseSellPriceHotfixRowLikeCpp {
    pub id: u32,
    pub sell_price: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ItemSparseSellPriceHotfixRowsLikeCpp {
    pub official: Vec<ItemSparseSellPriceHotfixRowLikeCpp>,
    pub custom: Vec<ItemSparseSellPriceHotfixRowLikeCpp>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ItemSparseSellPriceHotfixLoadOutcomeLikeCpp {
    Loaded(ItemSparseSellPriceHotfixRowsLikeCpp),
    Failed { reason: String },
}

impl ItemSparseSellPriceHotfixLoadOutcomeLikeCpp {
    pub fn into_sell_price_pairs_like_cpp(
        self,
    ) -> Result<(Vec<(u32, u32)>, Vec<(u32, u32)>), String> {
        match self {
            Self::Loaded(rows) => Ok((
                rows.official
                    .into_iter()
                    .map(|r| (r.id, r.sell_price))
                    .collect(),
                rows.custom
                    .into_iter()
                    .map(|r| (r.id, r.sell_price))
                    .collect(),
            )),
            Self::Failed { reason } => Err(reason),
        }
    }
}

pub trait ItemSparseSellPriceHotfixPersistencePortLikeCpp: Send + Sync {
    fn load_item_sparse_sell_price_hotfix_rows_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, ItemSparseSellPriceHotfixLoadOutcomeLikeCpp>;
}
