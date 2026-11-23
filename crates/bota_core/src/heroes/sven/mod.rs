//! Sven: his numbers, his body, his abilities, his talents, and the pure
//! functions of them.

pub(crate) mod data;
pub mod formulas;
pub mod kit;
pub mod numbers;

pub use formulas::{
    storm_bolt_range, storm_bolt_speed, wrath_of_god_damage, wrath_of_god_per_strength_milli,
};
pub use kit::{
    GODS_STRENGTH, GREAT_CLEAVE, HERO_DEF, STORM_BOLT, SVEN, SVEN_TALENTS, WARCRY, WRATH_OF_GOD,
};

use crate::EffectDef;
use crate::effect::{buff, fleeting, hidden};
use crate::heroes::HeroEntry;

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        STORM_BOLT,
        GREAT_CLEAVE,
        WARCRY,
        GODS_STRENGTH,
        WRATH_OF_GOD,
    ],
    effects: &[
        fleeting(138, "modifier_sven_warcry"),
        buff(139, "modifier_sven_warcry_barrier"),
        buff(140, "modifier_sven_gods_strength"),
        EffectDef {
            kept_through_death: true,
            ..hidden(141, "modifier_sven_wrath_of_god")
        },
        buff(142, "modifier_sven_stormbolt_hide"),
    ],
    data: &data::NPC_DOTA_HERO_SVEN,
    ability_data: data::ABILITY_ROWS,
};
