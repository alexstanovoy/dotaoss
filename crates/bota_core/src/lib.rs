//! The rules of bota a player may know: balance tables and pure integer
//! functions of them.
//!
//! The server applies these rules to its world; a client applies the same
//! rules to what it sees. Nothing here holds a world, an entity handle, a
//! random stream, a clock or any I/O, so nothing here can reveal hidden
//! state: a hidden quantity enters a function only as a parameter.

#![forbid(unsafe_code)]

mod ability;
mod ability_draft;
mod ability_neutral;
mod ability_queries;
pub use ability_draft::{
    AD_TALENT_GOLD, HeroDraftPool, draftable_kit, is_hero_innate, is_linked_sub_ability,
    linked_rank_parent, linked_sub_abilities, replacement_action, scepter_granted_ability,
    shard_granted_ability, talent_applies_to_abilities, talent_slot_applies_to_abilities,
};
mod aggro;
mod aoe;
mod attack_class;
mod aura;
mod buyback;
mod camp;
mod camp_roster_data;
pub use camp_roster_data::PATCH_CAMP_ROSTERS;
mod cast_rule;
mod catalogue;
mod cells;
mod chance;
pub mod control;
pub mod creep_data;
mod damage;
mod data;
pub mod descriptors;
mod growth_clock;
mod lifesteal;
mod map_data;
mod potency_data;
mod roshan_data;
pub mod unit_data;
pub use growth_clock::*;
pub use lifesteal::*;
pub use map_data::{DEMO_HOME_SHOPS, DOTA_HOME_SHOPS, DOTA_MAP_PACKAGE, DOTA_NO_WARDS};
mod ward;
pub use ward::*;
mod base_blocker;
pub use base_blocker::*;
mod banner;
pub use banner::*;
mod disassembly;
mod economy;
mod effect;
mod fingerprint;
mod hero;
mod hero_data;
pub mod heroes;
mod hit_count;
mod item;
mod item_data;
mod item_support;
mod item_table;
mod lair;
mod lotus;
mod map;
mod modifier;
mod movement;
mod neutral_crafting;
mod neutral_data;
mod neutral_item_data;
pub use neutral_crafting::*;
pub use neutral_item_data::NEUTRAL_CRAFTING;
mod objective;
mod order_controls;
pub use order_controls::*;
mod order_rules;
pub use order_rules::*;
mod charges;
mod place;
mod progress;
mod protect;
mod purchase;
mod rates;
mod regen;
mod roshan;
mod roster;
pub mod rules;
mod rune;
mod scan;
mod shop;
mod sight;
mod standing;
mod storage;
mod table;
mod talent;
mod terrain;
mod text;
pub use storage::*;
mod time_of_day;
mod tree_index;
mod typed_value;
mod unit;
mod unit_definition;
mod unit_kind;
mod unit_neutral;
mod upgrades;
mod wave;
mod wave_data;
pub use upgrades::*;

#[cfg(test)]
mod tests;

pub use ability::*;
pub use ability_neutral::*;
pub use ability_queries::*;
pub use aggro::*;
pub use aoe::*;
pub use attack_class::*;
pub use aura::*;
pub use buyback::*;
pub use camp::*;
pub use cast_rule::*;
pub use catalogue::*;
pub use cells::*;
pub use chance::*;
pub use charges::*;
pub use damage::*;
pub use disassembly::*;
pub use economy::*;
pub use effect::*;
pub use fingerprint::*;
pub use hero::*;
pub use hero_data::*;
pub use heroes::*;
pub use hit_count::*;
pub use item::*;
pub use item_data::*;
pub use item_support::*;
pub use item_table::*;
pub use lair::*;
pub use lotus::*;
pub use map::*;
pub use modifier::*;
pub use movement::*;
pub use objective::*;
pub use place::*;
pub use progress::*;
pub use protect::*;
pub use purchase::*;
pub use rates::*;
pub use regen::*;
pub use roshan::*;
pub use roster::*;
pub use rune::*;
pub use scan::*;
pub use shop::*;
pub use sight::*;
pub use standing::*;
pub use talent::*;
pub use terrain::*;
pub use text::*;
pub use time_of_day::*;
pub use tree_index::TreeIndex;
pub use typed_value::*;
pub use unit::*;
pub use unit_definition::*;
pub use unit_kind::*;
pub use unit_neutral::*;
pub use wave::*;
