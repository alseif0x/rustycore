mod damage;
mod death;
mod melee;
mod regeneration;
mod state;
mod vitals;

pub use damage::{
    DAMAGE_DROWNING_LIKE_CPP, DAMAGE_EXHAUSTED_LIKE_CPP, DAMAGE_FALL_LIKE_CPP,
    DAMAGE_FALL_TO_VOID_LIKE_CPP, DAMAGE_FIRE_LIKE_CPP, DAMAGE_LAVA_LIKE_CPP,
    DAMAGE_SLIME_LIKE_CPP, PlayerDamageResultLikeCpp,
};
pub use state::{PLAYER_FLAGS_IN_PVP_LIKE_CPP, SPELL_PVP_RULES_ENABLED_LIKE_CPP};
