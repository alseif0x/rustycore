use crate::handlers::test_support::session_helpers::*;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use wow_constants::{DeathState, PowerType, ServerOpcodes, SpellCastResult};
use wow_core::{ObjectGuid, Position, guid::HighGuid};
use wow_entities::{AppliedAuraRef, Creature, Pet, PetType, Player, UNIT_MASK_TOTEM};
use wow_packet::WorldPacket;
use wow_packet::packets::movement::MovementInfo;
use wow_packet::packets::spell::{SpellCastVisual, SpellTargetData};
use wow_persistence::{
    ItemTemplateAddonCatalogPersistencePortLikeCpp, ItemTemplateAddonCatalogRequestLikeCpp,
    ItemTemplateAddonLootMetadataOutcomeLikeCpp, ItemTemplateAddonMoneyOutcomeLikeCpp,
    PersistenceFutureLikeCpp,
};

use super::{ITEM_FLAGS_CU_FOLLOW_LOOT_RULES_LIKE_CPP, ItemTemplateAddonLootMetadataLikeCpp};
use crate::session::{
    AuraApplication, RepresentedAuraEffectLikeCpp, RepresentedPendingSpellCastRequestLikeCpp,
    SessionPlayerController, SharedCanonicalMapManager, SpellCastMetadata, SpellCastState,
};

mod fixtures;
mod port_fixtures;
mod spell_stores;
#[allow(unused_imports)]
use fixtures::*;
#[allow(unused_imports)]
use port_fixtures::*;
#[allow(unused_imports)]
use spell_stores::*;

mod aura;
mod cast;
mod cooldown_completion;
mod misc;
mod mount;
mod totem;
