// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! C++ 3.4.3 `PlayerChoice` wire packets (`QuestPackets.h:685-773`,
//! `QuestPackets.cpp:693-823`, `Opcodes.cpp:340,1346`):
//! - `DisplayPlayerChoice` (`SMSG_DISPLAY_PLAYER_CHOICE = 0x2FFC`, `CONNECTION_TYPE_REALM`).
//! - `ChoiceResponse` payload reader (`CMSG_CHOICE_RESPONSE = 0xBADD` in C++ 3.4.3 `Opcodes.h:751`;
//!   wire payload codec is ready for binding once a target-build capture confirms the opcode ID).

use wow_constants::ServerOpcodes;
use wow_core::ObjectGuid;

use crate::packets::item::ItemInstance;
use crate::{PacketError, ServerPacket, WorldPacket};

/// C++ `WorldPackets::Quest::PlayerChoiceResponseRewardEntry` (`QuestPackets.h:685-689`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PlayerChoiceResponseRewardEntry {
    pub item: ItemInstance,
    pub quantity: i32,
}

impl PlayerChoiceResponseRewardEntry {
    pub fn write(&self, pkt: &mut WorldPacket) {
        self.item.write(pkt);
        pkt.write_int32(self.quantity);
    }
}

/// C++ `WorldPackets::Quest::PlayerChoiceResponseReward` (`QuestPackets.h:691-705`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PlayerChoiceResponseReward {
    pub title_id: i32,
    pub package_id: i32,
    pub skill_line_id: i32,
    pub skill_point_count: u32,
    pub arena_point_count: u32,
    pub honor_point_count: u32,
    pub money: u64,
    pub xp: u32,
    pub items: Vec<PlayerChoiceResponseRewardEntry>,
    pub currencies: Vec<PlayerChoiceResponseRewardEntry>,
    pub factions: Vec<PlayerChoiceResponseRewardEntry>,
    pub item_choices: Vec<PlayerChoiceResponseRewardEntry>,
}

impl PlayerChoiceResponseReward {
    pub fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_int32(self.title_id);
        pkt.write_int32(self.package_id);
        pkt.write_int32(self.skill_line_id);
        pkt.write_uint32(self.skill_point_count);
        pkt.write_uint32(self.arena_point_count);
        pkt.write_uint32(self.honor_point_count);
        pkt.write_uint64(self.money);
        pkt.write_uint32(self.xp);
        pkt.write_uint32(self.items.len() as u32);
        pkt.write_uint32(self.currencies.len() as u32);
        pkt.write_uint32(self.factions.len() as u32);
        pkt.write_uint32(self.item_choices.len() as u32);

        for item in &self.items {
            item.write(pkt);
        }
        for currency in &self.currencies {
            currency.write(pkt);
        }
        for faction in &self.factions {
            faction.write(pkt);
        }
        for item_choice in &self.item_choices {
            item_choice.write(pkt);
        }
    }
}

/// C++ `WorldPackets::Quest::PlayerChoiceResponseMawPower` (`QuestPackets.h:707-716`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PlayerChoiceResponseMawPower {
    pub unused_901_1: i32,
    pub type_art_file_id: i32,
    pub rarity: Option<i32>,
    pub rarity_color: Option<u32>,
    pub unused_901_2: i32,
    pub spell_id: i32,
    pub max_stacks: i32,
}

impl PlayerChoiceResponseMawPower {
    pub fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_int32(self.unused_901_1);
        pkt.write_int32(self.type_art_file_id);
        pkt.write_int32(self.unused_901_2);
        pkt.write_int32(self.spell_id);
        pkt.write_int32(self.max_stacks);
        pkt.write_bit(self.rarity.is_some());
        pkt.write_bit(self.rarity_color.is_some());
        pkt.flush_bits();

        if let Some(rarity) = self.rarity {
            pkt.write_int32(rarity);
        }
        if let Some(rarity_color) = self.rarity_color {
            pkt.write_uint32(rarity_color);
        }
    }
}

/// C++ `WorldPackets::Quest::PlayerChoiceResponse` (`QuestPackets.h:718-738`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PlayerChoiceResponse {
    pub response_id: i32,
    pub response_identifier: u16,
    pub choice_art_file_id: i32,
    pub flags: i32,
    pub widget_set_id: u32,
    pub ui_texture_atlas_element_id: u32,
    pub sound_kit_id: u32,
    pub group_id: u8,
    pub ui_texture_kit_id: i32,
    pub answer: String,
    pub header: String,
    pub sub_header: String,
    pub button_tooltip: String,
    pub description: String,
    pub confirmation: String,
    pub reward: Option<PlayerChoiceResponseReward>,
    pub reward_quest_id: Option<u32>,
    pub maw_power: Option<PlayerChoiceResponseMawPower>,
}

impl PlayerChoiceResponse {
    pub fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_int32(self.response_id);
        pkt.write_uint16(self.response_identifier);
        pkt.write_int32(self.choice_art_file_id);
        pkt.write_int32(self.flags);
        pkt.write_uint32(self.widget_set_id);
        pkt.write_uint32(self.ui_texture_atlas_element_id);
        pkt.write_uint32(self.sound_kit_id);
        pkt.write_uint8(self.group_id);
        pkt.write_int32(self.ui_texture_kit_id);

        pkt.write_bits(self.answer.len() as u32, 9);
        pkt.write_bits(self.header.len() as u32, 9);
        pkt.write_bits(self.sub_header.len() as u32, 7);
        pkt.write_bits(self.button_tooltip.len() as u32, 9);
        pkt.write_bits(self.description.len() as u32, 11);
        pkt.write_bits(self.confirmation.len() as u32, 7);
        pkt.write_bit(self.reward_quest_id.is_some());
        pkt.write_bit(self.reward.is_some());
        pkt.write_bit(self.maw_power.is_some());
        pkt.flush_bits();

        if let Some(reward) = &self.reward {
            reward.write(pkt);
        }

        pkt.write_string(&self.answer);
        pkt.write_string(&self.header);
        pkt.write_string(&self.sub_header);
        pkt.write_string(&self.button_tooltip);
        pkt.write_string(&self.description);
        pkt.write_string(&self.confirmation);

        if let Some(reward_quest_id) = self.reward_quest_id {
            pkt.write_uint32(reward_quest_id);
        }
        if let Some(maw_power) = &self.maw_power {
            maw_power.write(pkt);
        }
    }
}

/// C++ `WorldPackets::Quest::DisplayPlayerChoice` (`SMSG_DISPLAY_PLAYER_CHOICE = 0x2FFC`,
/// `CONNECTION_TYPE_REALM`, `QuestPackets.cpp:792-815`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DisplayPlayerChoice {
    pub sender_guid: ObjectGuid,
    pub choice_id: i32,
    pub ui_texture_kit_id: i32,
    pub sound_kit_id: u32,
    pub close_ui_sound_kit_id: u32,
    pub num_rerolls: u8,
    /// C++ `WorldPackets::Duration<Seconds, int64>` (`PacketUtilities.h:288-315`).
    pub duration_secs: i64,
    pub question: String,
    pub pending_choice_text: String,
    pub responses: Vec<PlayerChoiceResponse>,
    pub close_choice_frame: bool,
    pub hide_warboard_header: bool,
    pub keep_open_after_choice: bool,
}

impl ServerPacket for DisplayPlayerChoice {
    const OPCODE: ServerOpcodes = ServerOpcodes::DisplayPlayerChoice;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_int32(self.choice_id);
        pkt.write_uint32(self.responses.len() as u32);
        pkt.write_packed_guid(&self.sender_guid);
        pkt.write_int32(self.ui_texture_kit_id);
        pkt.write_uint32(self.sound_kit_id);
        pkt.write_uint32(self.close_ui_sound_kit_id);
        pkt.write_uint8(self.num_rerolls);
        pkt.write_int64(self.duration_secs);
        pkt.write_bits(self.question.len() as u32, 8);
        pkt.write_bits(self.pending_choice_text.len() as u32, 8);
        pkt.write_bit(self.close_choice_frame);
        pkt.write_bit(self.hide_warboard_header);
        pkt.write_bit(self.keep_open_after_choice);
        pkt.flush_bits();

        for response in &self.responses {
            response.write(pkt);
        }

        pkt.write_string(&self.question);
        pkt.write_string(&self.pending_choice_text);
    }
}

/// C++ `WorldPackets::Quest::ChoiceResponse` (`QuestPackets.h:762-772`,
/// `QuestPackets.cpp:817-822`).
///
/// `CMSG_CHOICE_RESPONSE` is `0xBADD` in C++ 3.4.3 `Opcodes.h:751`, so this payload
/// reader does not fabricate a `ClientOpcodes` constant; once a target-build capture
/// provides the wire opcode ID it can be mounted directly on the dispatch registry.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChoiceResponse {
    pub choice_id: i32,
    pub response_identifier: i32,
    pub is_reroll: bool,
}

impl ChoiceResponse {
    pub fn read_payload(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let choice_id = pkt.read_int32()?;
        let response_identifier = pkt.read_int32()?;
        let is_reroll = pkt.read_bit()?;
        Ok(Self {
            choice_id,
            response_identifier,
            is_reroll,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packets::item::ItemBonuses;

    fn read_item_instance(pkt: &mut WorldPacket) -> ItemInstance {
        let item_id = pkt.read_int32().unwrap();
        let random_properties_seed = pkt.read_int32().unwrap();
        let random_properties_id = pkt.read_int32().unwrap();
        let has_bonus = pkt.read_bit().unwrap();
        pkt.reset_bits();
        let mod_count = pkt.read_bits(6).unwrap();
        pkt.reset_bits();
        assert_eq!(mod_count, 0);
        let item_bonus = if has_bonus {
            let context = pkt.read_uint8().unwrap();
            let count = pkt.read_uint32().unwrap();
            let mut bonus_list_ids = Vec::with_capacity(count as usize);
            for _ in 0..count {
                bonus_list_ids.push(pkt.read_uint32().unwrap() as i32);
            }
            Some(ItemBonuses {
                context,
                bonus_list_ids,
            })
        } else {
            None
        };
        ItemInstance {
            item_id,
            random_properties_seed,
            random_properties_id,
            item_bonus,
            modifications: Default::default(),
        }
    }

    #[test]
    fn display_player_choice_encodes_exact_cpp_343_wire_layout() {
        let sender = ObjectGuid::create_creature_like_cpp(1, 571, 20001, 42);
        let pkt = DisplayPlayerChoice {
            sender_guid: sender,
            choice_id: 321,
            ui_texture_kit_id: 17,
            sound_kit_id: 880,
            close_ui_sound_kit_id: 881,
            num_rerolls: 2,
            duration_secs: 600,
            question: "Choose your boon".into(),
            pending_choice_text: "Pending".into(),
            responses: vec![PlayerChoiceResponse {
                response_id: 7001,
                response_identifier: 3,
                choice_art_file_id: 12345,
                flags: 0x04,
                widget_set_id: 99,
                ui_texture_atlas_element_id: 100,
                sound_kit_id: 101,
                group_id: 2,
                ui_texture_kit_id: 19,
                answer: "Accept".into(),
                header: "Header".into(),
                sub_header: "Sub".into(),
                button_tooltip: "Tip".into(),
                description: "Full description".into(),
                confirmation: "Sure?".into(),
                reward: Some(PlayerChoiceResponseReward {
                    title_id: 45,
                    package_id: 12,
                    skill_line_id: 171,
                    skill_point_count: 5,
                    arena_point_count: 25,
                    honor_point_count: 150,
                    money: 50_000,
                    xp: 4_200,
                    items: vec![PlayerChoiceResponseRewardEntry {
                        item: ItemInstance {
                            item_id: 49623,
                            item_bonus: Some(ItemBonuses {
                                context: 0,
                                bonus_list_ids: vec![501, 502],
                            }),
                            ..ItemInstance::default()
                        },
                        quantity: 1,
                    }],
                    currencies: vec![PlayerChoiceResponseRewardEntry {
                        item: ItemInstance {
                            item_id: 395,
                            ..ItemInstance::default()
                        },
                        quantity: 40,
                    }],
                    factions: vec![PlayerChoiceResponseRewardEntry {
                        item: ItemInstance {
                            item_id: 1106,
                            ..ItemInstance::default()
                        },
                        quantity: 250,
                    }],
                    item_choices: vec![PlayerChoiceResponseRewardEntry {
                        item: ItemInstance {
                            item_id: 40395,
                            ..ItemInstance::default()
                        },
                        quantity: 2,
                    }],
                }),
                reward_quest_id: Some(13245),
                maw_power: Some(PlayerChoiceResponseMawPower {
                    unused_901_1: 0,
                    type_art_file_id: 777,
                    rarity: Some(4),
                    rarity_color: Some(0xFFAA_BBCC),
                    unused_901_2: 0,
                    spell_id: 55000,
                    max_stacks: 3,
                }),
            }],
            close_choice_frame: false,
            hide_warboard_header: true,
            keep_open_after_choice: true,
        };

        let bytes = pkt.to_bytes();
        let opcode = u16::from_le_bytes([bytes[0], bytes[1]]);
        assert_eq!(opcode, ServerOpcodes::DisplayPlayerChoice as u16);

        let mut reader = WorldPacket::from_bytes(&bytes);
        reader.skip_opcode();
        assert_eq!(reader.read_int32().unwrap(), 321);
        assert_eq!(reader.read_uint32().unwrap(), 1);
        assert_eq!(reader.read_packed_guid().unwrap(), sender);
        assert_eq!(reader.read_int32().unwrap(), 17);
        assert_eq!(reader.read_uint32().unwrap(), 880);
        assert_eq!(reader.read_uint32().unwrap(), 881);
        assert_eq!(reader.read_uint8().unwrap(), 2);
        assert_eq!(reader.read_int64().unwrap(), 600);

        let q_len = reader.read_bits(8).unwrap() as usize;
        let pending_len = reader.read_bits(8).unwrap() as usize;
        assert!(!reader.read_bit().unwrap());
        assert!(reader.read_bit().unwrap());
        assert!(reader.read_bit().unwrap());
        reader.reset_bits();

        // Response header
        assert_eq!(reader.read_int32().unwrap(), 7001);
        assert_eq!(reader.read_uint16().unwrap(), 3);
        assert_eq!(reader.read_int32().unwrap(), 12345);
        assert_eq!(reader.read_int32().unwrap(), 0x04);
        assert_eq!(reader.read_uint32().unwrap(), 99);
        assert_eq!(reader.read_uint32().unwrap(), 100);
        assert_eq!(reader.read_uint32().unwrap(), 101);
        assert_eq!(reader.read_uint8().unwrap(), 2);
        assert_eq!(reader.read_int32().unwrap(), 19);

        let ans_len = reader.read_bits(9).unwrap() as usize;
        let hdr_len = reader.read_bits(9).unwrap() as usize;
        let sub_len = reader.read_bits(7).unwrap() as usize;
        let tip_len = reader.read_bits(9).unwrap() as usize;
        let desc_len = reader.read_bits(11).unwrap() as usize;
        let conf_len = reader.read_bits(7).unwrap() as usize;
        assert!(reader.read_bit().unwrap()); // has_reward_quest_id
        assert!(reader.read_bit().unwrap()); // has_reward
        assert!(reader.read_bit().unwrap()); // has_maw_power
        reader.reset_bits();

        // Reward block
        assert_eq!(reader.read_int32().unwrap(), 45);
        assert_eq!(reader.read_int32().unwrap(), 12);
        assert_eq!(reader.read_int32().unwrap(), 171);
        assert_eq!(reader.read_uint32().unwrap(), 5);
        assert_eq!(reader.read_uint32().unwrap(), 25);
        assert_eq!(reader.read_uint32().unwrap(), 150);
        assert_eq!(reader.read_uint64().unwrap(), 50_000);
        assert_eq!(reader.read_uint32().unwrap(), 4_200);
        assert_eq!(reader.read_uint32().unwrap(), 1); // items
        assert_eq!(reader.read_uint32().unwrap(), 1); // currencies
        assert_eq!(reader.read_uint32().unwrap(), 1); // factions
        assert_eq!(reader.read_uint32().unwrap(), 1); // item_choices

        let item0 = read_item_instance(&mut reader);
        assert_eq!(item0.item_id, 49623);
        assert_eq!(item0.item_bonus.unwrap().bonus_list_ids, vec![501, 502]);
        assert_eq!(reader.read_int32().unwrap(), 1);

        let cur0 = read_item_instance(&mut reader);
        assert_eq!(cur0.item_id, 395);
        assert_eq!(reader.read_int32().unwrap(), 40);

        let fac0 = read_item_instance(&mut reader);
        assert_eq!(fac0.item_id, 1106);
        assert_eq!(reader.read_int32().unwrap(), 250);

        let choice0 = read_item_instance(&mut reader);
        assert_eq!(choice0.item_id, 40395);
        assert_eq!(reader.read_int32().unwrap(), 2);

        // Response strings
        assert_eq!(reader.read_string(ans_len).unwrap(), "Accept");
        assert_eq!(reader.read_string(hdr_len).unwrap(), "Header");
        assert_eq!(reader.read_string(sub_len).unwrap(), "Sub");
        assert_eq!(reader.read_string(tip_len).unwrap(), "Tip");
        assert_eq!(reader.read_string(desc_len).unwrap(), "Full description");
        assert_eq!(reader.read_string(conf_len).unwrap(), "Sure?");

        // Optional trailing fields
        assert_eq!(reader.read_uint32().unwrap(), 13245);
        assert_eq!(reader.read_int32().unwrap(), 0);
        assert_eq!(reader.read_int32().unwrap(), 777);
        assert_eq!(reader.read_int32().unwrap(), 0);
        assert_eq!(reader.read_int32().unwrap(), 55000);
        assert_eq!(reader.read_int32().unwrap(), 3);
        assert!(reader.read_bit().unwrap()); // has rarity
        assert!(reader.read_bit().unwrap()); // has rarity_color
        reader.reset_bits();
        assert_eq!(reader.read_int32().unwrap(), 4);
        assert_eq!(reader.read_uint32().unwrap(), 0xFFAA_BBCC);

        // Top-level strings
        assert_eq!(reader.read_string(q_len).unwrap(), "Choose your boon");
        assert_eq!(reader.read_string(pending_len).unwrap(), "Pending");
        assert_eq!(reader.remaining(), 0);
    }

    #[test]
    fn choice_response_reads_exact_cpp_343_payload() {
        let mut pkt = WorldPacket::new_empty();
        pkt.write_int32(321);
        pkt.write_int32(3);
        pkt.write_bit(true);
        pkt.flush_bits();

        let mut reader = WorldPacket::from_bytes(pkt.data());
        let parsed = ChoiceResponse::read_payload(&mut reader).unwrap();
        assert_eq!(
            parsed,
            ChoiceResponse {
                choice_id: 321,
                response_identifier: 3,
                is_reroll: true,
            }
        );
    }
}
