// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Canonical creature-owned finite vendor stock (`Creature::m_vendorItemCounts`,
//! `Creature.cpp:3038-3105`, D-H11 / #48).
//!
//! Storing finite vendor item counts directly on the canonical `Creature`
//! incarnation guarantees cross-session stock sharing and atomic stock
//! updates inside the canonical map lock.

use super::*;

/// C++ `VendorItemCount` (`Creature.h`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CreatureVendorItemCountLikeCpp {
    pub count: u32,
    pub last_increment_time: u64,
}

fn vendor_stock_refill_like_cpp(
    current_count: u32,
    elapsed_secs: u64,
    incr_time: u32,
    buy_count: u32,
    max_count: u32,
) -> (u32, bool) {
    if max_count == 0 || current_count >= max_count || incr_time == 0 {
        return (current_count.min(max_count), current_count >= max_count);
    }
    let increments = elapsed_secs / u64::from(incr_time);
    if increments == 0 {
        return (current_count, false);
    }
    let restored = increments.saturating_mul(u64::from(buy_count.max(1)));
    let next = u64::from(current_count).saturating_add(restored);
    if next >= u64::from(max_count) {
        (max_count, true)
    } else {
        (next as u32, false)
    }
}

impl Creature {
    /// C++ `Creature::GetVendorItemCurrentCount` (`Creature.cpp:3038-3070`).
    pub fn vendor_item_current_count_like_cpp(
        &mut self,
        item_id: u32,
        max_count: u32,
        incr_time: u32,
        buy_count: u32,
    ) -> u32 {
        self.vendor_item_current_count_at_like_cpp(
            item_id,
            max_count,
            incr_time,
            buy_count,
            game_time_secs_like_cpp().max(0) as u64,
        )
    }

    /// Deterministic timestamp variant of [`Self::vendor_item_current_count_like_cpp`].
    pub fn vendor_item_current_count_at_like_cpp(
        &mut self,
        item_id: u32,
        max_count: u32,
        incr_time: u32,
        buy_count: u32,
        now_secs: u64,
    ) -> u32 {
        if max_count == 0 {
            return 0;
        }
        let Some(entry) = self.vendor_item_counts.get(&item_id).copied() else {
            return max_count;
        };
        let elapsed = now_secs.saturating_sub(entry.last_increment_time);
        let (next, full) =
            vendor_stock_refill_like_cpp(entry.count, elapsed, incr_time, buy_count, max_count);
        if full {
            self.vendor_item_counts.remove(&item_id);
            max_count
        } else if let Some(slot) = self.vendor_item_counts.get_mut(&item_id) {
            slot.count = next;
            if incr_time > 0 && elapsed >= u64::from(incr_time) {
                slot.last_increment_time = now_secs;
            }
            slot.count
        } else {
            next
        }
    }

    /// C++ `Creature::UpdateVendorItemCurrentCount` (`Creature.cpp:3072-3105`).
    pub fn update_vendor_item_current_count_like_cpp(
        &mut self,
        item_id: u32,
        max_count: u32,
        incr_time: u32,
        buy_count: u32,
        used_count: u32,
    ) -> u32 {
        self.update_vendor_item_current_count_at_like_cpp(
            item_id,
            max_count,
            incr_time,
            buy_count,
            used_count,
            game_time_secs_like_cpp().max(0) as u64,
        )
    }

    /// Deterministic timestamp variant of [`Self::update_vendor_item_current_count_like_cpp`].
    pub fn update_vendor_item_current_count_at_like_cpp(
        &mut self,
        item_id: u32,
        max_count: u32,
        incr_time: u32,
        buy_count: u32,
        used_count: u32,
        now_secs: u64,
    ) -> u32 {
        if max_count == 0 {
            return 0;
        }
        let current = self.vendor_item_current_count_at_like_cpp(
            item_id,
            max_count,
            incr_time,
            buy_count,
            now_secs,
        );
        let next = current.saturating_sub(used_count);
        self.vendor_item_counts.insert(
            item_id,
            CreatureVendorItemCountLikeCpp {
                count: next,
                last_increment_time: now_secs,
            },
        );
        next
    }

    /// Returns whether the creature currently tracks a depleted stock entry for `item_id`.
    pub fn has_vendor_item_count_like_cpp(&self, item_id: u32) -> bool {
        self.vendor_item_counts.contains_key(&item_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creature_vendor_stock_tracks_depletion_and_cpp_refill() {
        let mut creature = Creature::new(false);
        // Full stock before first purchase.
        assert_eq!(
            creature.vendor_item_current_count_at_like_cpp(700, 5, 60, 1, 1_000),
            5
        );
        assert!(!creature.has_vendor_item_count_like_cpp(700));

        // Session A buys 3 -> 2 remaining.
        assert_eq!(
            creature.update_vendor_item_current_count_at_like_cpp(700, 5, 60, 1, 3, 1_000),
            2
        );
        assert!(creature.has_vendor_item_count_like_cpp(700));

        // Session B observes 2 remaining immediately, then 4 after 120s.
        assert_eq!(
            creature.vendor_item_current_count_at_like_cpp(700, 5, 60, 1, 1_030),
            2
        );
        assert_eq!(
            creature.vendor_item_current_count_at_like_cpp(700, 5, 60, 1, 1_120),
            4
        );

        // Full restock erases entry matching Creature.cpp:3061.
        assert_eq!(
            creature.vendor_item_current_count_at_like_cpp(700, 5, 60, 1, 1_240),
            5
        );
        assert!(!creature.has_vendor_item_count_like_cpp(700));
    }
}
