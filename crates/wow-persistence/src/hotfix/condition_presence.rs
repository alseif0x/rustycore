//! SQLx-free startup contract for effective condition record presence and UnitCondition rows.

use crate::PersistenceFutureLikeCpp;

/// One SQL row from `hotfixes.unit_condition` (`DB2LoadInfo.h:6096-6126`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UnitConditionHotfixRowLikeCpp {
    pub id: u32,
    pub flags: u8,
    pub variable: [u8; 8],
    pub op: [i8; 8],
    pub value: [i32; 8],
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConditionPresenceRows {
    pub player_condition_ids: Vec<u32>,
    pub unit_condition_ids: Vec<u32>,
    pub unit_condition_rows: Vec<UnitConditionHotfixRowLikeCpp>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConditionPresenceLoadOutcome {
    Loaded(ConditionPresenceRows),
    Failed { reason: String },
}

pub trait ConditionPresencePersistencePort: Send + Sync {
    fn load_condition_presence_rows(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, ConditionPresenceLoadOutcome>;
}
