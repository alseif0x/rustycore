// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Scoped SQL bindings for `character_stats` (`Player::_SaveStats`, `Player.cpp:20490-20531`, D-H8).

use crate::params::PreparedStatement;
use crate::statements::CharStatements;
use wow_persistence::PlayerCharacterStatsSaveLikeCpp;

pub(crate) fn delete_stats_statement_like_cpp(guid: u64) -> PreparedStatement {
    let mut stmt = PreparedStatement::for_statement(CharStatements::DEL_CHAR_STATS);
    stmt.set_u64(0, guid);
    stmt
}

/// Binds all 35 parameters of `CharStatements::INS_CHAR_STATS` in exact C++
/// `Player::_SaveStats` (`Player.cpp:20504-20529`) column order.
pub(crate) fn insert_stats_statement_like_cpp(
    guid: u64,
    stats: &PlayerCharacterStatsSaveLikeCpp,
) -> PreparedStatement {
    let mut stmt = PreparedStatement::for_statement(CharStatements::INS_CHAR_STATS);
    stmt.set_u64(0, guid);
    stmt.set_u32(1, stats.max_health);
    for (idx, &max_power) in stats.max_powers.iter().enumerate() {
        stmt.set_u32(2 + idx, max_power);
    }
    stmt.set_u32(12, stats.strength);
    stmt.set_u32(13, stats.agility);
    stmt.set_u32(14, stats.stamina);
    stmt.set_u32(15, stats.intellect);
    stmt.set_u32(16, stats.armor);
    stmt.set_u32(17, stats.res_holy);
    stmt.set_u32(18, stats.res_fire);
    stmt.set_u32(19, stats.res_nature);
    stmt.set_u32(20, stats.res_frost);
    stmt.set_u32(21, stats.res_shadow);
    stmt.set_u32(22, stats.res_arcane);
    stmt.set_f32(23, stats.block_pct);
    stmt.set_f32(24, stats.dodge_pct);
    stmt.set_f32(25, stats.parry_pct);
    stmt.set_f32(26, stats.crit_pct);
    stmt.set_f32(27, stats.ranged_crit_pct);
    stmt.set_f32(28, stats.spell_crit_pct);
    stmt.set_u32(29, stats.attack_power);
    stmt.set_u32(30, stats.ranged_attack_power);
    stmt.set_u32(31, stats.spell_power);
    stmt.set_u32(32, stats.resilience);
    stmt.set_f32(33, stats.mastery);
    stmt.set_i32(34, stats.versatility);
    stmt
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::statements::StatementDef;

    #[test]
    fn character_stats_statements_bind_all_35_cpp_columns() {
        let stats = PlayerCharacterStatsSaveLikeCpp {
            max_health: 12_345,
            max_powers: [4_000, 100, 0, 100, 0, 0, 0, 0, 0, 0],
            strength: 120,
            agility: 85,
            stamina: 210,
            intellect: 340,
            armor: 2_500,
            res_holy: 0,
            res_fire: 25,
            res_nature: 10,
            res_frost: 15,
            res_shadow: 20,
            res_arcane: 30,
            block_pct: 5.0,
            dodge_pct: 6.5,
            parry_pct: 4.25,
            crit_pct: 12.0,
            ranged_crit_pct: 11.0,
            spell_crit_pct: 18.5,
            attack_power: 600,
            ranged_attack_power: 450,
            spell_power: 1_100,
            resilience: 0,
            mastery: 8.0,
            versatility: 3,
        };
        let del = delete_stats_statement_like_cpp(42);
        assert_eq!(del.sql(), CharStatements::DEL_CHAR_STATS.sql());
        assert_eq!(del.params().len(), 1);

        let ins = insert_stats_statement_like_cpp(42, &stats);
        assert_eq!(ins.sql(), CharStatements::INS_CHAR_STATS.sql());
        assert_eq!(ins.params().len(), 35);
    }
}
