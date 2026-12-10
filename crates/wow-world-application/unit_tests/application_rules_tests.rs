//! Session-free application inventory-slot, bank-move, and trainer-store tests
//! moved from `wow-world` (`handlers/{character_tests/{item_3,spell},trainer/tests/admission}.rs`)
//! under #1441 T1.

use std::sync::Arc;

use crate::inventory_swap::{
    bank_store_destination_applies_obtain_spells_like_cpp,
    inventory_storage_move_quest_directions_like_cpp,
};
use crate::loaded_inventory_slot_count_with_legacy_rust_compat;
use crate::trainer_purchase::{
    TRAINER_GOSSIP_NPC_FLAGS_LIKE_CPP, TRAINER_LIST_NPC_FLAGS_LIKE_CPP,
    resolve_creature_trainer_like_cpp, trainer_list_required_npc_flags_like_cpp,
};
use wow_data::trainer::{
    CreatureTrainerRowLikeCpp, TrainerLikeCpp, TrainerLocaleRowLikeCpp, TrainerRowLikeCpp,
    TrainerSpellRowLikeCpp, TrainerStoreLikeCpp,
};
use wow_entities::{
    BANK_SLOT_BAG_START, BANK_SLOT_ITEM_START, INVENTORY_DEFAULT_SIZE, INVENTORY_SLOT_BAG_0,
    INVENTORY_SLOT_BAG_START, INVENTORY_SLOT_ITEM_START,
};
use wow_world_inventory::InventoryStorageTargetLikeCpp;

const CREATURE_ENTRY: u32 = 900_001;

fn trainer_row(id: u32, trainer_type: u8, greeting: &str) -> TrainerRowLikeCpp {
    TrainerRowLikeCpp {
        id,
        trainer_type,
        greeting: greeting.to_string(),
    }
}

fn trainer_store_from_rows(
    trainer_rows: Vec<TrainerRowLikeCpp>,
    spell_rows: Vec<TrainerSpellRowLikeCpp>,
    locale_rows: Vec<TrainerLocaleRowLikeCpp>,
    creature_rows: Vec<CreatureTrainerRowLikeCpp>,
) -> Arc<TrainerStoreLikeCpp> {
    Arc::new(
        TrainerStoreLikeCpp::from_rows_like_cpp(
            trainer_rows,
            spell_rows,
            locale_rows,
            creature_rows,
            |_| true,
            |_| true,
            |_| true,
            |_, _| true,
        )
        .store,
    )
}

#[test]
fn legacy_zero_inventory_slots_loads_base_backpack_capacity() {
    assert_eq!(
        loaded_inventory_slot_count_with_legacy_rust_compat(0),
        INVENTORY_DEFAULT_SIZE
    );
    assert_eq!(loaded_inventory_slot_count_with_legacy_rust_compat(24), 24);
}

#[test]
fn inventory_move_quest_checks_only_cross_bank_boundary_like_cpp() {
    assert_eq!(
        inventory_storage_move_quest_directions_like_cpp(
            INVENTORY_SLOT_BAG_0,
            INVENTORY_SLOT_ITEM_START,
            InventoryStorageTargetLikeCpp::Inventory,
        ),
        (false, false),
        "ordinary and child inventory relocations must not re-credit quest items"
    );
    assert_eq!(
        inventory_storage_move_quest_directions_like_cpp(
            INVENTORY_SLOT_BAG_0,
            BANK_SLOT_ITEM_START,
            InventoryStorageTargetLikeCpp::Inventory,
        ),
        (false, true)
    );
    assert_eq!(
        inventory_storage_move_quest_directions_like_cpp(
            INVENTORY_SLOT_BAG_0,
            INVENTORY_SLOT_ITEM_START,
            InventoryStorageTargetLikeCpp::Bank,
        ),
        (true, false)
    );
}

#[test]
fn top_level_bank_destination_applies_obtain_spells_like_cpp_store_item() {
    assert!(bank_store_destination_applies_obtain_spells_like_cpp(
        INVENTORY_SLOT_BAG_0
    ));
    assert!(bank_store_destination_applies_obtain_spells_like_cpp(
        INVENTORY_SLOT_BAG_START
    ));
    assert!(
        !bank_store_destination_applies_obtain_spells_like_cpp(BANK_SLOT_BAG_START),
        "C++ _StoreItem excludes bank-bag containers but not bag-0 bank slots"
    );
}

#[test]
fn trainer_store_resolves_selected_default_and_discards_dangling_mappings_like_cpp() {
    assert_eq!(
        trainer_list_required_npc_flags_like_cpp(None),
        TRAINER_LIST_NPC_FLAGS_LIKE_CPP
    );
    assert_eq!(
        trainer_list_required_npc_flags_like_cpp(Some((900, 3))),
        TRAINER_GOSSIP_NPC_FLAGS_LIKE_CPP
    );

    let store = trainer_store_from_rows(
        vec![trainer_row(7, 0, "Selected"), trainer_row(8, 2, "Default")],
        Vec::new(),
        Vec::new(),
        vec![
            CreatureTrainerRowLikeCpp {
                creature_id: CREATURE_ENTRY,
                trainer_id: 8,
                menu_id: 0,
                option_id: 0,
            },
            CreatureTrainerRowLikeCpp {
                creature_id: CREATURE_ENTRY,
                trainer_id: 7,
                menu_id: 900,
                option_id: 3,
            },
        ],
    );
    assert_eq!(
        resolve_creature_trainer_like_cpp(store.as_ref(), CREATURE_ENTRY, Some((900, 3)))
            .map(TrainerLikeCpp::id_like_cpp),
        Some(7)
    );
    assert_eq!(
        resolve_creature_trainer_like_cpp(store.as_ref(), CREATURE_ENTRY, None)
            .map(TrainerLikeCpp::id_like_cpp),
        Some(8)
    );

    let dangling = TrainerStoreLikeCpp::from_rows_like_cpp(
        [trainer_row(8, 2, "Default")],
        Vec::<TrainerSpellRowLikeCpp>::new(),
        Vec::<TrainerLocaleRowLikeCpp>::new(),
        [
            CreatureTrainerRowLikeCpp {
                creature_id: CREATURE_ENTRY,
                trainer_id: 77,
                menu_id: 900,
                option_id: 3,
            },
            CreatureTrainerRowLikeCpp {
                creature_id: CREATURE_ENTRY,
                trainer_id: 8,
                menu_id: 0,
                option_id: 0,
            },
        ],
        |_| true,
        |_| true,
        |_| true,
        |_, _| true,
    );
    assert_eq!(
        dangling.report.skipped_creature_trainers_missing_trainer,
        vec![(CREATURE_ENTRY, 77, 900, 3)]
    );
    assert_eq!(
        resolve_creature_trainer_like_cpp(&dangling.store, CREATURE_ENTRY, Some((900, 3)))
            .map(TrainerLikeCpp::id_like_cpp),
        Some(8),
        "a selected mapping discarded at load must fall through to the default"
    );
}
