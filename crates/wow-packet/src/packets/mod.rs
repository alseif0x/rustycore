// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Packet definitions organized by category.

pub mod auction;
pub mod aura;
pub mod auth;
pub mod battleground_status;
pub mod battlenet;
pub mod channel_extra;
pub mod character;
pub mod character_lobby;
pub mod chat;
pub mod collection;
pub mod combat;
pub mod damage_shield;
pub mod gossip;
pub mod guild;
pub mod inspect;
pub mod instance;
pub mod item;
pub mod item_extra;
pub mod lfg;
pub mod loot;
pub mod mail;
pub mod misc;
pub mod movement;
pub mod party;
pub mod pet;
pub mod player_choice;
pub mod pvp_log;
pub mod query;
pub mod quest;
pub mod reputation;
pub mod social;
pub mod spell;
pub mod start_timer;
pub mod talent;
pub mod totem;
pub mod track_a_pet_pvp;
pub mod track_a_social_pvp;
pub mod trainer;
pub mod update;
pub mod vehicle;
pub mod void_storage;
pub mod warden;
pub mod who;
pub mod world_services;
