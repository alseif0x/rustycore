use std::sync::Arc;

use crate::session_policy::LootDropRatesLikeCpp;
use wow_loot::{
    LootFillOptions, LootItemRandomProperties, LootItemTemplateMetadata, LootStoreKind, LootStores,
};

impl crate::session::state::SessionWorldConfig {
    pub fn enable_ae_loot_like_cpp(&self) -> bool {
        self.enable_ae_loot_like_cpp
    }

    pub fn loot_drop_rates_like_cpp(&self) -> LootDropRatesLikeCpp {
        self.loot_drop_rates
    }
}

impl crate::session::state::SessionCatalogs {
    pub fn represented_gameobject_loot_ids_have_quest_loot_like_cpp(
        &self,
        loot_ids: impl IntoIterator<Item = u32>,
    ) -> bool {
        let Some(stores) = self.loot_stores.as_ref() else {
            return false;
        };
        let Some(store) = stores.get(&LootStoreKind::Gameobject) else {
            return false;
        };
        loot_ids
            .into_iter()
            .filter(|id| *id != 0)
            .any(|loot_id| store.have_quest_loot_for_like_cpp(loot_id, stores.as_ref()))
    }

    /// Get the C++ LootTemplates_* foundation stores.
    pub fn loot_stores(&self) -> Option<&Arc<LootStores>> {
        self.loot_stores.as_ref()
    }

    /// Roll `LootTemplates_Spell` (`LootStoreKind::Spell`) for `SPELL_EFFECT_CREATE_RANDOM_ITEM`
    /// (`59`, `SpellEffects.cpp:1427-1438` -> `Player::AutoStoreLoot`).
    #[must_use]
    pub fn roll_spell_loot_items_like_cpp(
        &self,
        spell_id: u32,
        is_tradeskill: bool,
    ) -> Vec<(u32, u32)> {
        if spell_id == 0 {
            return Vec::new();
        }
        let Some(stores) = self.loot_stores.as_ref() else {
            return Vec::new();
        };
        let Some(store) = stores.get(&LootStoreKind::Spell) else {
            return Vec::new();
        };
        let mut rng = rand::thread_rng();
        let options = LootFillOptions {
            item_context: if is_tradeskill {
                wow_constants::ItemContext::TradeSkill as u8
            } else {
                0
            },
            ..LootFillOptions::default()
        };
        let Ok(items) = store.fill_loot_like_cpp(
            spell_id,
            LootStoreKind::Spell,
            stores.as_ref(),
            options,
            &mut rng,
            |item_id| {
                let max_stack = self
                    .item_storage_template(item_id)
                    .map(|tpl| tpl.max_stack_size.max(1))
                    .unwrap_or(1);
                Some(LootItemTemplateMetadata {
                    max_stack,
                    has_multi_drop_flag: false,
                    has_follow_loot_rules_flag: false,
                })
            },
            |_| 1.0,
            |_| true,
            |_, _| LootItemRandomProperties { id: 0, seed: 0 },
        ) else {
            return Vec::new();
        };
        items
            .into_iter()
            .filter(|item| item.item_id > 0 && item.count > 0)
            .map(|item| (item.item_id, item.count))
            .collect()
    }

    /// Roll `LootTemplates_Mail` (`LootStoreKind::Mail`) items for
    /// `MailDraft::prepareItems` (`Mail.cpp:116-131`), returning
    /// `(item_id, count, random_properties_id, random_properties_seed)`.
    #[must_use]
    pub fn roll_mail_template_loot_items_like_cpp(
        &self,
        mail_template_id: u16,
    ) -> Vec<(u32, u32, i32, i32)> {
        if mail_template_id == 0 {
            return Vec::new();
        }
        let Some(stores) = self.loot_stores.as_ref() else {
            return Vec::new();
        };
        let Some(store) = stores.get(&LootStoreKind::Mail) else {
            return Vec::new();
        };
        let mut rng = rand::thread_rng();
        let Ok(items) = store.fill_loot_like_cpp(
            u32::from(mail_template_id),
            LootStoreKind::Mail,
            stores.as_ref(),
            LootFillOptions::default(),
            &mut rng,
            |item_id| {
                let max_stack = self
                    .item_storage_template(item_id)
                    .map(|tpl| tpl.max_stack_size.max(1))
                    .unwrap_or(1);
                Some(LootItemTemplateMetadata {
                    max_stack,
                    has_multi_drop_flag: false,
                    has_follow_loot_rules_flag: false,
                })
            },
            |_| 1.0,
            |_| true,
            |_, _| LootItemRandomProperties { id: 0, seed: 0 },
        ) else {
            return Vec::new();
        };
        items
            .into_iter()
            .filter(|item| item.item_id > 0 && item.count > 0)
            .map(|item| {
                (
                    item.item_id,
                    item.count,
                    item.random_properties_id,
                    item.random_properties_seed,
                )
            })
            .collect()
    }
}
