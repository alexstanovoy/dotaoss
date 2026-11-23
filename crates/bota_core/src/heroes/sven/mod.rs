//! Sven: his numbers, his body, his abilities, his talents, and the pure
//! functions of them.

pub mod formulas;
pub mod kit;
pub mod numbers;

pub use formulas::{
    storm_bolt_range, storm_bolt_speed, wrath_of_god_damage, wrath_of_god_per_strength_milli,
};
pub use kit::{
    GODS_STRENGTH, GREAT_CLEAVE, HERO_DEF, STORM_BOLT, SVEN, SVEN_TALENTS, WARCRY, WRATH_OF_GOD,
};
