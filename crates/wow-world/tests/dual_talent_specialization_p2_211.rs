// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.211 end-to-end integration tests:
//! Live Dual Talent Specialization & Per-Spec Runtime Parity
//! (`SpellEffects.cpp:5057-5079`, `Spell.cpp:6446-6457`,
//! `Player.cpp:26894-27031, 28657-28668`):
//! - `SPELL_EFFECT_TALENT_SPEC_COUNT` (`161`) unlocks `bonus_groups = 1` and sends
//!   `SMSG_UPDATE_TALENT_DATA` with 2 spec slots; downgrading to `0` resets & switches to spec 0.
//! - `SPELL_EFFECT_TALENT_SPEC_SELECT` (`162`) reads `BasePoints` (not `MiscValue1`) and is
//!   rejected with `SMSG_CAST_FAILED(NotInBattleground)` while in an `InProgress` Battleground.
//! - Full `Player::ActivateTalentGroup`: saves outgoing `character_action`, dismisses active
//!   pet, strips `ChangeSpec` (`0x40`) auras, sends `UpdateActionButtons(2)`, unlearns outgoing
//!   talent spells & removes outgoing glyph auras, switches `active_group`, learns incoming
//!   talent spells & applies incoming glyph auras, loads incoming `character_action` & sends
//!   `UpdateActionButtons(1)`, emits `SMSG_UPDATE_TALENT_DATA`, and zeroes Mana + `PowerUpdate`.
//! - `Player::SaveToDB` persists `characters.activeTalentGroup` & `characters.bonusTalentGroups`.

use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use wow_constants::ServerOpcodes;
use wow_constants::spell::SpellCastResult;
use wow_constants::unit::{DeathState, PowerType};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::spell::spell_effect_types;
use wow_data::{
    GlyphPropertiesEntry, GlyphPropertiesStore, SpellEffectInfo, SpellInfo, SpellStore,
    TalentEntry, TalentStore,
};
use wow_entities::{
    AuraApplicationLikeCpp, MapObjectRecord, Pet, PetType, Player, SpellCastMetadata,
};
use wow_map::{ManagedMapKind, MapKey};
use wow_packet::packets::spell::{SpellCastVisual, SpellTargetData};
use wow_persistence::{
    AccountCollectionLoadOutcomeLikeCpp, AccountCollectionLoadRequestLikeCpp,
    AccountCollectionSaveLikeCpp, PersistenceFutureLikeCpp, PersistenceOutcomeLikeCpp,
    PlayerActionButtonLoadRowLikeCpp, PlayerActionButtonsSaveLikeCpp,
    PlayerBankSlotPurchaseRequestLikeCpp, PlayerBuybackClearRequestLikeCpp,
    PlayerCharacterBaseLoadOutcomeLikeCpp, PlayerCharacterBaseLoadRequestLikeCpp,
    PlayerCharacterSaveRequestLikeCpp, PlayerCharacterSaveResultLikeCpp,
    PlayerCurrencySaveRequestLikeCpp, PlayerDurabilityRepairSaveLikeCpp,
    PlayerHomebindPersistenceRequestLikeCpp, PlayerInitialWorldStatesLoadOutcomeLikeCpp,
    PlayerLifecyclePortLikeCpp, PlayerLoginAdmissionLoadOutcomeLikeCpp,
    PlayerLoginAdmissionLoadRequestLikeCpp, PlayerLoginAuxiliaryLoadOutcomeLikeCpp,
    PlayerLoginAuxiliaryLoadRequestLikeCpp, PlayerLoginAuxiliaryLoadedLikeCpp,
    PlayerLoginItemRepairRequestLikeCpp, PlayerLoginPetTalentResetOutcomeLikeCpp,
    PlayerLoginTransportLoadOutcomeLikeCpp, PlayerLoginTransportLoadRequestLikeCpp,
    PlayerMoneyTransactionOutcomeLikeCpp, PlayerMoneyTransactionRequestLikeCpp,
    PlayerMoneyWriteRequestLikeCpp, PlayerOfflineMarkLikeCpp, PlayerOnlineMarkRequestLikeCpp,
    PlayerRealmCharacterCountRefreshRequestLikeCpp, PlayerTalentResetPersistenceRequestLikeCpp,
    PlayerUncageItemStateLoadOutcomeLikeCpp, PlayerUncageItemStateRequestLikeCpp,
    PlayerXpPersistenceRequestLikeCpp,
};
use wow_world::session::registry::build_dispatch_table;
use wow_world::session::{SessionHandlerCatalogsLikeCpp, SessionState, WorldSession};
use wow_world_application::drain_outer_post_cast_signals_with_glyphs_like_cpp;
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::DurableCreatureRuntimeCommandsLikeCpp;
use wow_world_core::session::{SessionHubHostLikeCpp, make_action_button_like_cpp};
use wow_world_instances::{
    BgTeamLikeCpp, bg_match_register_player_like_cpp, bg_runtime_end_match_like_cpp,
};
use wow_world_spell::{
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp,
    known_spells_like_cpp, learn_known_spell_like_cpp,
};
use wow_world_test_support::map_objects::shared_map_manager;

#[derive(Default)]
struct RecordingSpecLifecyclePort {
    actions_by_spec: Mutex<HashMap<u8, Vec<PlayerActionButtonLoadRowLikeCpp>>>,
    saved_action_specs: Mutex<Vec<PlayerActionButtonsSaveLikeCpp>>,
}

impl PlayerLifecyclePortLikeCpp for RecordingSpecLifecyclePort {
    fn mark_offline_like_cpp<'a>(
        &'a self,
        _: PlayerOfflineMarkLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        unimplemented!()
    }
    fn persist_homebind_like_cpp<'a>(
        &'a self,
        _: PlayerHomebindPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        unimplemented!()
    }
    fn clear_buyback_like_cpp<'a>(
        &'a self,
        _: PlayerBuybackClearRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        unimplemented!()
    }
    fn persist_money_transaction_like_cpp<'a>(
        &'a self,
        _: PlayerMoneyTransactionRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PlayerMoneyTransactionOutcomeLikeCpp> {
        unimplemented!()
    }
    fn persist_bank_slot_purchase_like_cpp<'a>(
        &'a self,
        _: PlayerBankSlotPurchaseRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PlayerMoneyTransactionOutcomeLikeCpp> {
        unimplemented!()
    }
    fn load_uncage_item_state_like_cpp<'a>(
        &'a self,
        _: PlayerUncageItemStateRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PlayerUncageItemStateLoadOutcomeLikeCpp> {
        unimplemented!()
    }
    fn persist_durability_repair_like_cpp<'a>(
        &'a self,
        _: PlayerDurabilityRepairSaveLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        unimplemented!()
    }
    fn persist_money_write_like_cpp<'a>(
        &'a self,
        _: PlayerMoneyWriteRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        unimplemented!()
    }
    fn persist_currency_save_like_cpp<'a>(
        &'a self,
        _: PlayerCurrencySaveRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        unimplemented!()
    }
    fn persist_talent_reset_like_cpp<'a>(
        &'a self,
        _: PlayerTalentResetPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        unimplemented!()
    }
    fn persist_xp_like_cpp<'a>(
        &'a self,
        _: PlayerXpPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        unimplemented!()
    }
    fn refresh_realm_character_count_like_cpp<'a>(
        &'a self,
        _: PlayerRealmCharacterCountRefreshRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        unimplemented!()
    }
    fn load_initial_world_states_like_cpp<'a>(
        &'a self,
    ) -> PersistenceFutureLikeCpp<'a, PlayerInitialWorldStatesLoadOutcomeLikeCpp> {
        unimplemented!()
    }
    fn load_login_transports_like_cpp<'a>(
        &'a self,
        _: PlayerLoginTransportLoadRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PlayerLoginTransportLoadOutcomeLikeCpp> {
        unimplemented!()
    }
    fn load_character_base_like_cpp<'a>(
        &'a self,
        _: PlayerCharacterBaseLoadRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PlayerCharacterBaseLoadOutcomeLikeCpp> {
        unimplemented!()
    }
    fn load_account_collection_like_cpp<'a>(
        &'a self,
        _: AccountCollectionLoadRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, AccountCollectionLoadOutcomeLikeCpp> {
        unimplemented!()
    }
    fn load_login_admission_like_cpp<'a>(
        &'a self,
        _: PlayerLoginAdmissionLoadRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PlayerLoginAdmissionLoadOutcomeLikeCpp> {
        unimplemented!()
    }
    fn load_login_auxiliary_like_cpp<'a>(
        &'a self,
        request: PlayerLoginAuxiliaryLoadRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PlayerLoginAuxiliaryLoadOutcomeLikeCpp> {
        let out = match request {
            PlayerLoginAuxiliaryLoadRequestLikeCpp::ActionButtons { active_spec, .. } => {
                let rows = self
                    .actions_by_spec
                    .lock()
                    .unwrap()
                    .get(&active_spec)
                    .cloned()
                    .unwrap_or_default();
                PlayerLoginAuxiliaryLoadOutcomeLikeCpp::Loaded(
                    PlayerLoginAuxiliaryLoadedLikeCpp::ActionButtons(rows),
                )
            }
            _ => PlayerLoginAuxiliaryLoadOutcomeLikeCpp::Failed {
                reason: "unused".into(),
            },
        };
        Box::pin(async move { out })
    }
    fn persist_login_item_repairs_like_cpp<'a>(
        &'a self,
        _: PlayerLoginItemRepairRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        unimplemented!()
    }
    fn reset_login_pet_talents_like_cpp<'a>(
        &'a self,
        _: u64,
    ) -> PersistenceFutureLikeCpp<'a, PlayerLoginPetTalentResetOutcomeLikeCpp> {
        unimplemented!()
    }
    fn mark_player_online_like_cpp<'a>(
        &'a self,
        _: PlayerOnlineMarkRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        unimplemented!()
    }
    fn save_account_collection_like_cpp<'a>(
        &'a self,
        _: AccountCollectionSaveLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        unimplemented!()
    }
    fn save_character_like_cpp<'a>(
        &'a self,
        request: PlayerCharacterSaveRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PlayerCharacterSaveResultLikeCpp> {
        let committed = request.committed_groups_like_cpp();
        Box::pin(async move {
            PlayerCharacterSaveResultLikeCpp {
                outcome: PersistenceOutcomeLikeCpp::Applied { rows: 1 },
                committed,
            }
        })
    }
    fn persist_action_buttons_for_spec_like_cpp<'a>(
        &'a self,
        _player_guid: u64,
        buttons: PlayerActionButtonsSaveLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        let rows: Vec<PlayerActionButtonLoadRowLikeCpp> = buttons
            .rows
            .iter()
            .map(|r| PlayerActionButtonLoadRowLikeCpp {
                button: r.button,
                action: r.packed_action & 0x00FF_FFFF,
                button_type: (r.packed_action >> 24) as u8,
            })
            .collect();
        self.actions_by_spec
            .lock()
            .unwrap()
            .insert(buttons.spec, rows);
        let saved_rows = buttons.rows.len() as u64 + 1;
        self.saved_action_specs.lock().unwrap().push(buttons);
        Box::pin(async move { PersistenceOutcomeLikeCpp::Applied { rows: saved_rows } })
    }
}

fn make_spell(spell_id: i32, effect: u32, bp: i32, m1: i32) -> SpellInfo {
    SpellInfo {
        spell_id,
        cast_time_ms: 0,
        cooldown_ms: 0,
        recovery_time_ms: 0,
        effect_type: effect,
        effect_base_points: bp,
        effect_bonus_coefficient: 0.0,
        aura_type: None,
        display_flags: 0,
        requires_spell_focus: 0,
        power_costs: Vec::new(),
        effects: vec![SpellEffectInfo {
            effect_index: 0,
            effect,
            effect_base_points: bp,
            effect_misc_value_1: m1,
            implicit_target_1: 1,
            ..Default::default()
        }],
    }
}

fn drain(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(raw) = rx.try_recv() {
        if raw.len() >= 2 {
            out.push((u16::from_le_bytes([raw[0], raw[1]]), raw[2..].to_vec()));
        }
    }
    out
}

#[tokio::test]
async fn p2_211_dual_talent_specialization_unlock_bg_gate_swap_and_persistence_parity() {
    const SPELL_DUAL_SPEC_UNLOCK: i32 = 63_624;
    const SPELL_DUAL_SPEC_DOWNGRADE: i32 = 63_625;
    const SPELL_ACTIVATE_SECONDARY: i32 = 63_644;
    const TALENT_SPEC0_ID: u32 = 101;
    const TALENT_SPEC1_ID: u32 = 102;
    const SPELL_SPEC0_TALENT: i32 = 2_001;
    const SPELL_SPEC1_TALENT: i32 = 2_002;
    const GLYPH_SPEC0_ID: u16 = 10;
    const GLYPH_SPEC1_ID: u16 = 20;
    const SPELL_GLYPH_SPEC0: i32 = 3_001;
    const SPELL_GLYPH_SPEC1: i32 = 3_002;
    const SPELL_CHANGE_SPEC_AURA: i32 = 4_001;

    let mut spell_store = SpellStore::new();
    spell_store.insert(
        SPELL_DUAL_SPEC_UNLOCK,
        make_spell(
            SPELL_DUAL_SPEC_UNLOCK,
            spell_effect_types::SPELL_EFFECT_TALENT_SPEC_COUNT,
            1,
            0,
        ),
    );
    spell_store.insert(
        SPELL_DUAL_SPEC_DOWNGRADE,
        make_spell(
            SPELL_DUAL_SPEC_DOWNGRADE,
            spell_effect_types::SPELL_EFFECT_TALENT_SPEC_COUNT,
            0,
            0,
        ),
    );
    // Intentionally set misc_value_1 = 99 and base_points = 1 to prove BasePoints is used (`SpellEffects.cpp:5078`).
    spell_store.insert(
        SPELL_ACTIVATE_SECONDARY,
        make_spell(
            SPELL_ACTIVATE_SECONDARY,
            spell_effect_types::SPELL_EFFECT_TALENT_SPEC_SELECT,
            1,
            99,
        ),
    );
    spell_store.insert(SPELL_SPEC0_TALENT, make_spell(SPELL_SPEC0_TALENT, 0, 0, 0));
    spell_store.insert(SPELL_SPEC1_TALENT, make_spell(SPELL_SPEC1_TALENT, 0, 0, 0));
    spell_store.insert(
        SPELL_GLYPH_SPEC0,
        make_spell(
            SPELL_GLYPH_SPEC0,
            spell_effect_types::SPELL_EFFECT_APPLY_AURA,
            0,
            0,
        ),
    );
    spell_store.insert(
        SPELL_GLYPH_SPEC1,
        make_spell(
            SPELL_GLYPH_SPEC1,
            spell_effect_types::SPELL_EFFECT_APPLY_AURA,
            0,
            0,
        ),
    );
    spell_store.insert(
        SPELL_CHANGE_SPEC_AURA,
        make_spell(
            SPELL_CHANGE_SPEC_AURA,
            spell_effect_types::SPELL_EFFECT_APPLY_AURA,
            0,
            0,
        ),
    );
    let spell_store = Arc::new(spell_store);

    let talent_store = Arc::new(TalentStore::from_entries([
        TalentEntry {
            id: TALENT_SPEC0_ID,
            description: String::new(),
            tier_id: 0,
            flags: 0,
            column_index: 0,
            tab_id: 1,
            class_id: 8,
            spec_id: 0,
            spell_id: SPELL_SPEC0_TALENT,
            overrides_spell_id: 0,
            required_spell_id: 0,
            category_mask: [0; 2],
            spell_rank: [SPELL_SPEC0_TALENT, 0, 0, 0, 0, 0, 0, 0, 0],
            prereq_talent: [0; 3],
            prereq_rank: [0; 3],
        },
        TalentEntry {
            id: TALENT_SPEC1_ID,
            description: String::new(),
            tier_id: 0,
            flags: 0,
            column_index: 1,
            tab_id: 1,
            class_id: 8,
            spec_id: 0,
            spell_id: SPELL_SPEC1_TALENT,
            overrides_spell_id: 0,
            required_spell_id: 0,
            category_mask: [0; 2],
            spell_rank: [SPELL_SPEC1_TALENT, 0, 0, 0, 0, 0, 0, 0, 0],
            prereq_talent: [0; 3],
            prereq_rank: [0; 3],
        },
    ]));
    let glyph_props = GlyphPropertiesStore::from_entries([
        GlyphPropertiesEntry {
            id: u32::from(GLYPH_SPEC0_ID),
            spell_id: SPELL_GLYPH_SPEC0 as u32,
            glyph_type: 0,
            glyph_exclusive_category_id: 0,
            spell_icon_file_data_id: 0,
            glyph_slot_flags: 0,
        },
        GlyphPropertiesEntry {
            id: u32::from(GLYPH_SPEC1_ID),
            spell_id: SPELL_GLYPH_SPEC1 as u32,
            glyph_type: 0,
            glyph_exclusive_category_id: 0,
            spell_icon_file_data_id: 0,
            glyph_slot_flags: 0,
        },
    ]);

    let lifecycle_port = Arc::new(RecordingSpecLifecyclePort::default());
    lifecycle_port.actions_by_spec.lock().unwrap().insert(
        1,
        vec![PlayerActionButtonLoadRowLikeCpp {
            button: 0,
            action: 1_002,
            button_type: 0,
        }],
    );

    let canonical = shared_map_manager();
    let player_reg = Arc::new(PlayerRegistry::default());
    let pos = Position::new(100.0, 100.0, 10.0, 0.0);
    let player_guid = ObjectGuid::create_player(1, 211_001);
    let pet_guid = ObjectGuid::create_world_object(HighGuid::Pet, 0, 1, 0, 0, 416, 211_900);

    let handle = {
        let mut guard = canonical.lock().unwrap();
        guard.create_map_entry(0, 0, 0, ManagedMapKind::World);
        let mut p = Box::new(Player::new(Some(211_001), false));
        p.unit_mut().world_mut().object_mut().create(player_guid);
        p.unit_mut().set_class(8); // Mage
        p.unit_mut().set_level(40);
        p.unit_mut().set_death_state(DeathState::Alive);
        p.unit_mut().set_power_index(PowerType::Mana, Some(0));
        p.unit_mut().set_display_power(PowerType::Mana);
        p.unit_mut().set_max_power(PowerType::Mana, 1_000);
        p.unit_mut().set_power(PowerType::Mana, 500);
        p.set_character_points_like_cpp(31);
        let mut rt = p.talent_runtime_like_cpp().clone();
        rt.mark_talents_loaded_like_cpp();
        rt.mark_glyphs_loaded_like_cpp();
        rt.add_talent_like_cpp(0, TALENT_SPEC0_ID, 0);
        rt.add_talent_like_cpp(1, TALENT_SPEC1_ID, 0);
        rt.set_glyph_like_cpp(0, 0, GLYPH_SPEC0_ID);
        rt.set_glyph_like_cpp(1, 0, GLYPH_SPEC1_ID);
        p.replace_talent_runtime_like_cpp(rt);
        p.set_action_button_like_cpp(0, 1_001, 0);
        p.mark_action_buttons_loaded_like_cpp();
        // Seed outgoing glyph aura + ChangeSpec (0x40) aura on player.
        let auras = &mut p.unit_mut().subsystems_mut().auras;
        auras.insert_runtime_application_like_cpp(AuraApplicationLikeCpp {
            spell_id: SPELL_GLYPH_SPEC0,
            difficulty_id: 0,
            caster_guid: player_guid,
            slot: 0,
            duration_total: -1,
            duration_remaining: -1,
            stack_count: 1,
            aura_flags: 0x09,
            effect_mask: 1,
            aura_interrupt_flags: 0,
            aura_interrupt_flags2: 0,
            represented_effect: None,
            represented_amount: 0,
            represented_effect_amounts: Vec::new(),
            represented_misc_value: None,
            represented_multiplier: 1.0,
            applied_at: Instant::now(),
        });
        auras.insert_runtime_application_like_cpp(AuraApplicationLikeCpp {
            spell_id: SPELL_CHANGE_SPEC_AURA,
            difficulty_id: 0,
            caster_guid: player_guid,
            slot: 1,
            duration_total: 60_000,
            duration_remaining: 60_000,
            stack_count: 1,
            aura_flags: 0x09,
            effect_mask: 1,
            aura_interrupt_flags: 0,
            aura_interrupt_flags2: 0x0000_0040, // SpellAuraInterruptFlags2::ChangeSpec
            represented_effect: None,
            represented_amount: 0,
            represented_effect_amounts: Vec::new(),
            represented_misc_value: None,
            represented_multiplier: 1.0,
            applied_at: Instant::now(),
        });
        let h = guard.install_detached_player_like_cpp(p).unwrap();
        guard
            .attach_player_like_cpp(h, MapKey::new(0, 0), pos)
            .unwrap();

        let mut pet = Pet::new(player_guid, PetType::Summon);
        pet.creature_mut()
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(pet_guid);
        pet.creature_mut()
            .unit_mut()
            .world_mut()
            .object_mut()
            .set_entry(416);
        pet.creature_mut()
            .unit_mut()
            .world_mut()
            .set_map(0, 0)
            .unwrap();
        pet.creature_mut().unit_mut().world_mut().relocate(pos);
        guard
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_pet(pet).unwrap())
            .unwrap();
        h
    };

    let (_ptx, prx) = flume::bounded(8);
    let (stx, srx) = flume::unbounded();
    let (rtx, rrx) = flume::unbounded();
    let mut session = WorldSession::new(
        211_001,
        "DualSpecMage".into(),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
        prx,
        stx.clone(),
        build_dispatch_table(),
    );
    session.set_canonical_map_manager(Arc::clone(&canonical));
    session.set_player_registry(Arc::clone(&player_reg));
    wow_world_character::CharacterLoginHostLikeCpp::lifecycle_mut(&mut session)
        .set_player_lifecycle_port_like_cpp(
            Arc::clone(&lifecycle_port) as Arc<dyn PlayerLifecyclePortLikeCpp>
        );
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.install_realm_send_channel_for_test(rtx.clone());
        core.player_guid = Some(player_guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = 0;
    }
    {
        let cat = wow_world_quest::QuestItemStorageHostLikeCpp::catalogs_mut(&mut session);
        cat.spell_catalogs.spell_store = Some(Arc::clone(&spell_store));
        cat.talent_store = Some(Arc::clone(&talent_store));
    }
    session.set_state(SessionState::LoggedIn);
    SessionHubHostLikeCpp::hub_mut(&mut session).attach_resummoned_player_pet_like_cpp(pet_guid);
    learn_known_spell_like_cpp(&mut session, SPELL_SPEC0_TALENT);

    player_reg.register_or_replace(
        player_guid,
        PlayerSessionRegistrationLikeCpp {
            identity: PlayerDirectoryIdentityLikeCpp::new_with_bnet(
                "DualSpecMage",
                211_001,
                0,
                0,
                1,
                8,
                0,
                0,
                "enUS",
                Some(handle),
            ),
            placement: PlayerDirectoryPlacementLikeCpp {
                map_id: 0,
                instance_id: 0,
                position: pos,
                is_in_world: true,
                level: 40,
                is_alive: true,
            },
            active_loot_rolls: Vec::new(),
            send_tx: stx,
            realm_send_tx: rtx,
            command_tx: session.session_command_tx(),
            session_phase_tx: detached_session_phase_rail_like_cpp(),
            durable_creature_runtime_commands_like_cpp: Arc::new(Mutex::new(
                DurableCreatureRuntimeCommandsLikeCpp::default(),
            )),
            client_visible_guids_like_cpp: Default::default(),
            client_visible_transports_like_cpp: Default::default(),
            advanced_combat_logging_enabled_like_cpp: Arc::new(AtomicBool::new(false)),
            visibility_refresh_pending_like_cpp: Arc::new(AtomicBool::new(false)),
        },
        Arc::new(DurableLootMoneyPersistenceTrackerLikeCpp::default()),
    );

    let hc = SessionHandlerCatalogsLikeCpp::default();
    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);

    // 1. Unlock Dual Talent Specialization (`SPELL_EFFECT_TALENT_SPEC_COUNT`, BasePoints = 1).
    let _ = drain(&srx);
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut session,
        &item_gen,
        &hc.creature_spawns,
        SPELL_DUAL_SPEC_UNLOCK,
        player_guid,
        player_guid,
        SpellCastVisual::default(),
        SpellTargetData::default(),
        SpellCastMetadata::default(),
    )
    .await
    .expect("Dual Spec unlock cast succeeds");
    drain_outer_post_cast_signals_with_glyphs_like_cpp(
        &mut session,
        None,
        None,
        Some(&glyph_props),
    )
    .await;
    {
        let rt = SessionHubHostLikeCpp::hub_ref(&session)
            .player_talent_runtime_snapshot_like_cpp()
            .unwrap();
        assert_eq!(rt.bonus_groups_like_cpp(), 1);
        assert_eq!(rt.active_group_like_cpp(), 0);
    }
    assert!(
        drain(&srx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::UpdateTalentData as u16),
        "EffectTalentSpecCount must send SMSG_UPDATE_TALENT_DATA"
    );

    // 2. Active InProgress Battleground blocks SPELL_EFFECT_TALENT_SPEC_SELECT (`Spell.cpp:6446-6457`).
    bg_match_register_player_like_cpp(489, 211_777, player_guid, BgTeamLikeCpp::Alliance);
    let bg_cast_res =
        execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
            &mut session,
            &item_gen,
            &hc.creature_spawns,
            SPELL_ACTIVATE_SECONDARY,
            player_guid,
            player_guid,
            SpellCastVisual::default(),
            SpellTargetData::default(),
            SpellCastMetadata {
                from_client: true,
                ..Default::default()
            },
        )
        .await;
    assert!(
        bg_cast_res.is_err() || {
            let mut pkts = drain(&srx);
            pkts.extend(drain(&rrx));
            pkts.iter().any(|(op, body)| {
                *op == ServerOpcodes::CastFailed as u16
                    && body.contains(&(SpellCastResult::NotInBattleground as u8))
            })
        }
    );
    assert_eq!(
        SessionHubHostLikeCpp::hub_ref(&session).represented_active_talent_group_like_cpp(),
        Some(0),
        "spec switch must not happen during an InProgress BG"
    );
    let _ = bg_runtime_end_match_like_cpp(489, 211_777, BgTeamLikeCpp::Alliance);
    let _ = drain(&srx);

    // 3. Outside BG: Activate Secondary Spec (`63644`, BasePoints = 1, MiscValue1 = 99).
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut session,
        &item_gen,
        &hc.creature_spawns,
        SPELL_ACTIVATE_SECONDARY,
        player_guid,
        player_guid,
        SpellCastVisual::default(),
        SpellTargetData::default(),
        SpellCastMetadata {
            from_client: true,
            ..Default::default()
        },
    )
    .await
    .expect("Activate Secondary Spec cast succeeds outside BG");
    drain_outer_post_cast_signals_with_glyphs_like_cpp(
        &mut session,
        None,
        None,
        Some(&glyph_props),
    )
    .await;

    let mut pkts = drain(&srx);
    pkts.extend(drain(&rrx));
    let action_btn_reasons: Vec<u8> = pkts
        .iter()
        .filter(|(op, _)| *op == ServerOpcodes::UpdateActionButtons as u16)
        .filter_map(|(_, body)| body.last().copied())
        .collect();
    assert_eq!(
        action_btn_reasons,
        vec![2, 1],
        "ActivateTalentGroup must emit UpdateActionButtons(2) clear then UpdateActionButtons(1) load"
    );
    assert!(
        pkts.iter()
            .any(|(op, _)| *op == ServerOpcodes::UpdateTalentData as u16),
        "ActivateTalentGroup must emit SMSG_UPDATE_TALENT_DATA"
    );
    assert!(
        pkts.iter()
            .any(|(op, _)| *op == ServerOpcodes::PowerUpdate as u16),
        "ActivateTalentGroup must emit SMSG_POWER_UPDATE when zeroing Mana"
    );
    assert!(
        pkts.iter()
            .any(|(op, _)| *op == ServerOpcodes::PetSpellsMessage as u16),
        "ActivateTalentGroup must dismiss active pet and send ClearPetSpells (PetSpellsMessage)"
    );

    // Verify outgoing spec-0 action bar was saved and incoming spec-1 action bar loaded.
    let saved_specs = lifecycle_port.saved_action_specs.lock().unwrap();
    assert_eq!(saved_specs.len(), 1);
    assert_eq!(saved_specs[0].spec, 0);
    assert_eq!(
        saved_specs[0].rows[0].packed_action,
        make_action_button_like_cpp(1_001, 0)
    );
    drop(saved_specs);
    assert_eq!(
        SessionHubHostLikeCpp::hub_ref(&session).represented_action_button_like_cpp(0),
        Some(make_action_button_like_cpp(1_002, 0)),
        "Spec-1 action button must replace spec-0 action button"
    );

    // Verify talents, spells, glyphs, ChangeSpec aura, pet despawn, and Mana=0.
    let known = known_spells_like_cpp(&session);
    assert!(
        !known.contains(&SPELL_SPEC0_TALENT),
        "spec-0 talent spell must be unlearned"
    );
    assert!(
        known.contains(&SPELL_SPEC1_TALENT),
        "spec-1 talent spell must be learned"
    );
    {
        let guard = canonical.lock().unwrap();
        let map = guard.find_map(0, 0).unwrap().map();
        assert!(
            map.get_typed_pet(pet_guid)
                .is_none_or(|pet| pet.is_removed()),
            "active pet must be marked removed / queued for despawn"
        );
        let p = map.get_typed_player(player_guid).unwrap();
        assert!(p.unit().subsystems().control.pet_guid().is_empty());
        assert_eq!(p.talent_runtime_like_cpp().active_group_like_cpp(), 1);
        assert_eq!(
            p.unit().get_power(PowerType::Mana),
            0,
            "Mana must be zeroed on spec swap"
        );
        let aura_ids: Vec<i32> = p
            .unit()
            .subsystems()
            .auras
            .runtime_applications_like_cpp()
            .values()
            .map(|a| a.spell_id)
            .collect();
        assert!(
            !aura_ids.contains(&SPELL_CHANGE_SPEC_AURA),
            "ChangeSpec aura must be stripped"
        );
        assert!(
            !aura_ids.contains(&SPELL_GLYPH_SPEC0),
            "spec-0 glyph aura must be removed"
        );
        assert!(
            aura_ids.contains(&SPELL_GLYPH_SPEC1),
            "spec-1 glyph aura must be applied"
        );
    }

    // 4. Verify Player::SaveToDB projection captures `active_talent_group = 1` & `bonus_talent_groups = 1`.
    let (lifecycle_ref, hub_ref) =
        wow_world_character::CharacterLoginHostLikeCpp::split_lifecycle_ref(&session);
    let owner = wow_world_core::session::PlayerSaveOwnerAccessLikeCpp::new_like_cpp(
        hub_ref.core,
        Some(talent_store.as_ref()),
        Some(spell_store.as_ref()),
        None,
        None,
        None,
        None,
        None,
        None,
        Some(false),
    );
    let (save_req, _, _) = wow_world_lifecycle::capture_player_save_request_like_cpp(
        &owner,
        lifecycle_ref,
        1_700_000_100,
    )
    .expect("save request builds")
    .into_parts_like_cpp();
    assert_eq!(save_req.character.active_talent_group, 1);
    assert_eq!(save_req.character.bonus_talent_groups, 1);

    // 5. Downgrade bonus groups to 0 -> resets spec-1 talents and switches back to spec 0 (`Player.cpp:28663-28667`).
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut session,
        &item_gen,
        &hc.creature_spawns,
        SPELL_DUAL_SPEC_DOWNGRADE,
        player_guid,
        player_guid,
        SpellCastVisual::default(),
        SpellTargetData::default(),
        SpellCastMetadata::default(),
    )
    .await
    .expect("Dual Spec downgrade cast succeeds");
    drain_outer_post_cast_signals_with_glyphs_like_cpp(
        &mut session,
        None,
        None,
        Some(&glyph_props),
    )
    .await;
    {
        let rt = SessionHubHostLikeCpp::hub_ref(&session)
            .player_talent_runtime_snapshot_like_cpp()
            .unwrap();
        assert_eq!(rt.bonus_groups_like_cpp(), 0);
        assert_eq!(rt.active_group_like_cpp(), 0);
    }
    let known_after = known_spells_like_cpp(&session);
    assert!(
        !known_after.contains(&SPELL_SPEC1_TALENT),
        "downgrade must unlearn spec-1 talent spell"
    );
    assert!(
        known_after.contains(&SPELL_SPEC0_TALENT),
        "downgrade must restore spec-0 talent spell"
    );
}
