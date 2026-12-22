// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Character handler family: barber-chair appearance requests (`HandleAlterAppearance`, `HandleConfirmBarbersChoice`).

use tracing::warn;
use wow_constants::{Gender, UnitStandStateType};
use wow_entities::PlayerCustomizationChoice;
use wow_packet::packets::character::{
    AlterAppearance, BARBER_SHOP_RESULT_NO_MONEY_LIKE_CPP,
    BARBER_SHOP_RESULT_NOT_ON_CHAIR_LIKE_CPP, BARBER_SHOP_RESULT_SUCCESS_LIKE_CPP,
    BarberShopResult, ChrCustomizationChoice, ConfirmBarbersChoice,
};
use wow_packet::{ClientPacket, WorldPacket};
use wow_world_core::session::{
    CriteriaTypeLikeCpp, RepresentedAlterAppearanceLikeCpp, RepresentedConfirmBarbersChoiceLikeCpp,
};
use wow_world_entities::RepresentedGameObjectUseEffect;

use crate::character_handlers::CharacterHandlerCxLikeCpp;

/// C++ `SPELL_AURA_REMOVE_BARBER_SHOP_COST` (`SpellAuraDefines.h:318`, `Player.cpp:25430`).
const SPELL_AURA_REMOVE_BARBER_SHOP_COST_LIKE_CPP: i32 = 223;

impl CharacterHandlerCxLikeCpp<'_> {
    /// C++ `Player::IsSittingOnBarberChair` over the represented chair-use
    /// effects: the latest chair use by this Player at its current stand state.
    fn represented_is_on_barber_chair_like_cpp(&self) -> bool {
        let Some(player_guid) = self.hub.shared().core.player_guid() else {
            return false;
        };
        // `UnitStandStateType` is a fieldless `#[repr(u8)]` enum, so the
        // discriminant cast equals the former `ToPrimitive::to_u32` result.
        let Some(current_stand_state) = self
            .hub
            .shared()
            .resolved_player_stand_state_like_cpp()
            .map(|state| state as u32)
        else {
            return false;
        };

        self.world_entities
            .represented_gameobject_use_effects_since_like_cpp(0)
            .iter()
            .rev()
            .any(|effect| {
                matches!(
                    effect,
                    RepresentedGameObjectUseEffect::BarberChairUsed {
                        player_guid: effect_player_guid,
                        stand_state,
                        ..
                    } if *effect_player_guid == player_guid && *stand_state == current_stand_state
                )
            })
    }

    /// C++ `Player::GetBarberShopCost` (`Player.cpp:25428-25451`).
    fn compute_barber_shop_cost_like_cpp(&self, requested: &[ChrCustomizationChoice]) -> u64 {
        let shared = self.hub.shared();
        let mut free_by_aura = false;
        let mut current: Vec<(i32, i32)> = Vec::new();
        let mut level = shared.player_level_like_cpp();

        if let Some((has_free_aura, player_level, choices)) =
            shared.core.with_owned_player_like_cpp(|player| {
                let free = player
                    .unit()
                    .subsystems()
                    .auras
                    .has_aura_type_like_cpp(SPELL_AURA_REMOVE_BARBER_SHOP_COST_LIKE_CPP);
                let choices: Vec<(i32, i32)> = player
                    .gameplay_state()
                    .customizations
                    .iter()
                    .map(|c| (c.option_id as i32, c.choice_id as i32))
                    .collect();
                (free, player.level_like_cpp(), choices)
            })
        {
            free_by_aura = has_free_aura;
            level = player_level;
            current = choices;
        }

        if free_by_aura {
            return 0;
        }
        let Some(races) = shared.catalogs.chr.races_store.as_deref() else {
            return 0;
        };
        let requested_pairs: Vec<(i32, i32)> = requested
            .iter()
            .map(|c| (c.option_id, c.choice_id))
            .collect();
        races.barber_shop_cost_like_cpp(level, &current, &requested_pairs)
    }

    fn apply_barber_shop_player_mutation_like_cpp(
        &mut self,
        new_sex: Option<u8>,
        customizations: &[ChrCustomizationChoice],
        stand_up: bool,
    ) {
        let new_choices: Vec<PlayerCustomizationChoice> = customizations
            .iter()
            .map(|c| PlayerCustomizationChoice {
                option_id: c.option_id as u32,
                choice_id: c.choice_id as u32,
            })
            .collect();

        let _ = self.hub.core.with_owned_player_mut_like_cpp(|player| {
            if let Some(sex) = new_sex {
                let gender = match sex {
                    0 => Some(Gender::Male),
                    1 => Some(Gender::Female),
                    _ => None,
                };
                if let Some(gender) = gender
                    && player.data().native_sex != gender as u8
                {
                    player.set_native_gender(gender);
                    player.unit_mut().set_gender(gender);
                }
            }
            player.gameplay_state_mut().customizations = new_choices;
        });

        if stand_up {
            self.hub
                .set_player_stand_state_like_cpp(UnitStandStateType::Stand);
        }
    }

    /// Handle `CMSG_ALTER_APPEARANCE` (`CharacterHandler.cpp:1671-1735`).
    pub async fn handle_alter_appearance(&mut self, mut pkt: WorldPacket) {
        let request = match AlterAppearance::read(&mut pkt) {
            Ok(request) => request,
            Err(error) => {
                warn!("Bad AlterAppearance: {error}");
                return;
            }
        };

        if !self.represented_is_on_barber_chair_like_cpp() {
            self.publication_like_cpp().send_packet(&BarberShopResult {
                result: BARBER_SHOP_RESULT_NOT_ON_CHAIR_LIKE_CPP,
            });
            return;
        }

        let cost = self.compute_barber_shop_cost_like_cpp(&request.customizations);
        if cost > 0 {
            let current_money = self
                .inventory
                .resolved_player_money_like_cpp(self.hub.shared())
                .unwrap_or(0);
            if current_money < cost {
                self.publication_like_cpp().send_packet(&BarberShopResult {
                    result: BARBER_SHOP_RESULT_NO_MONEY_LIKE_CPP,
                });
                return;
            }
            let _ = self
                .inventory
                .set_player_gold_like_cpp(&mut self.hub, current_money - cost);
        }

        self.publication_like_cpp().send_packet(&BarberShopResult {
            result: BARBER_SHOP_RESULT_SUCCESS_LIKE_CPP,
        });

        self.apply_barber_shop_player_mutation_like_cpp(
            Some(request.new_sex),
            &request.customizations,
            true,
        );

        if cost > 0 {
            let _ = self
                .hub
                .shared()
                .update_achievement_criteria_like_cpp(
                    CriteriaTypeLikeCpp::MoneySpentAtBarberShop,
                    cost,
                );
        }
        let _ = self
            .hub
            .shared()
            .update_achievement_criteria_like_cpp(CriteriaTypeLikeCpp::GotHaircut, 1);

        self.inventory.record_represented_alter_appearance_like_cpp(
            &mut self.hub,
            RepresentedAlterAppearanceLikeCpp {
                new_sex: request.new_sex,
                customizations: request.customizations,
                customized_race: request.customized_race,
                customized_chr_model_id: request.customized_chr_model_id,
                cost,
            },
        );
    }

    /// Handle `CMSG_CONFIRM_BARBERS_CHOICE` (`CharacterHandler.cpp`).
    ///
    /// Computes `GetBarberShopCost`, rejects with `NoMoney` when the player lacks copper
    /// (never emitting a success packet), deducts copper, updates canonical customizations
    /// and criteria, and records the accepted request.
    pub async fn handle_confirm_barbers_choice(&mut self, mut pkt: WorldPacket) {
        let request = match ConfirmBarbersChoice::read(&mut pkt) {
            Ok(request) => request,
            Err(error) => {
                warn!("Bad ConfirmBarbersChoice: {error}");
                return;
            }
        };

        let cost = self.compute_barber_shop_cost_like_cpp(&request.customizations);
        if cost > 0 {
            let current_money = self
                .inventory
                .resolved_player_money_like_cpp(self.hub.shared())
                .unwrap_or(0);
            if current_money < cost {
                self.publication_like_cpp().send_packet(&BarberShopResult {
                    result: BARBER_SHOP_RESULT_NO_MONEY_LIKE_CPP,
                });
                return;
            }
            let _ = self
                .inventory
                .set_player_gold_like_cpp(&mut self.hub, current_money - cost);
        }

        self.apply_barber_shop_player_mutation_like_cpp(None, &request.customizations, false);

        if cost > 0 {
            let _ = self
                .hub
                .shared()
                .update_achievement_criteria_like_cpp(
                    CriteriaTypeLikeCpp::MoneySpentAtBarberShop,
                    cost,
                );
        }
        let _ = self
            .hub
            .shared()
            .update_achievement_criteria_like_cpp(CriteriaTypeLikeCpp::GotHaircut, 1);

        self.hub.record_represented_confirm_barbers_choice_like_cpp(
            RepresentedConfirmBarbersChoiceLikeCpp {
                customizations: request.customizations,
                cost,
            },
        );
    }
}
