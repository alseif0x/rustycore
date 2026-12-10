//! Session-free pet aura offline remaining-time rule test moved from
//! `wow-world` (`session/tests/scenarios_spell_state_14.rs`) under #1441 T1.

use crate::adjusted_represented_pet_aura_remain_time_like_cpp;

#[test]
fn represented_pet_aura_offline_remain_time_matches_cpp_arithmetic() {
    assert_eq!(
        adjusted_represented_pet_aura_remain_time_like_cpp(5_000, 3, true, true),
        Some(2_000)
    );
    assert_eq!(
        adjusted_represented_pet_aura_remain_time_like_cpp(3_000, 3, true, true),
        None,
        "C++ skips when remainTime / IN_MILLISECONDS <= timediff"
    );
    assert_eq!(
        adjusted_represented_pet_aura_remain_time_like_cpp(-1, 99, true, true),
        Some(-1),
        "C++ permanent auras do not tick offline"
    );
    assert_eq!(
        adjusted_represented_pet_aura_remain_time_like_cpp(5_000, 3, true, false),
        Some(5_000),
        "positive auras without SPELL_ATTR4_AURA_EXPIRES_OFFLINE keep their saved remainTime"
    );
    assert_eq!(
        adjusted_represented_pet_aura_remain_time_like_cpp(5_000, 3, false, false),
        Some(2_000),
        "C++ also ticks negative auras offline; represented SpellInfo::IsPositive is not wired yet"
    );
}
