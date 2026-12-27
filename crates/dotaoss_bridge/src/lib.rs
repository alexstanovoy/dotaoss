//! Bidirectional Dota 7.42a (build 7029) <-> `dotaoss` dictionary and order codec.
//!
//! `dotaoss_bridge` is a pure translation dictionary over [`dotaoss_proto`] and [`dotaoss_data`]:
//! - Zero file I/O
//! - Zero `.dem` replay parsing
//! - Zero simulation rules or cross-tick state
//! - Zero dependency on `dotaoss_core` or `dotaoss_world`

#![forbid(unsafe_code)]

pub mod names;
pub mod orders;
pub mod valve_heroes;
pub mod valve_items;

pub use names::{
    ABILITY_KEY_ALIASES, DOOM_SHARD_GOLEM, EFFECT_KEY_ALIASES, HERO_CLASS_ALIASES,
    ITEM_KEY_ALIASES, NAMESAKE_MODIFIERS, RENAMED_UNIT_SPELLS, TARGET_DUMMY_KEY, ability_by_key,
    ability_by_valve_key, ability_key, dota_control_modifier, dota_damage_type_const,
    dota_team_const, effect_by_key, effect_key, hero_by_key, hero_by_name, hero_by_valve_id,
    hero_key, item_by_key, item_by_name, item_by_valve_id, item_by_valve_key, item_key,
    lane_creep_key, neutral_by_key, neutral_by_valve_key, neutral_key, valve_id_from_hero_key,
    valve_id_from_item_key, valve_id_of_hero, valve_id_of_item, valve_u32_of_item,
};
pub use orders::{
    Aimed, Button, Code, DotaOrder, Handle, InvalidOrderCode, Names, Press, Unmapped, decode,
    decode_seat, encode, encode_seat, is_alt_cast_behavior, press_for_behavior,
};
