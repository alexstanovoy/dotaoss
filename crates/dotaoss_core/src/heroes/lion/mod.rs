//! Lion: his numbers, his body, his abilities, his talents, and the pure
//! functions of them.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/lion_data.rs"));
}
pub mod formulas;
pub mod kit;
pub mod numbers;
pub mod stats;

pub use formulas::{earth_spike_travel_distance, finger_of_death_damage};
pub use kit::{
    EARTH_SPIKE, FINGER_OF_DEATH, HERO_DEF, HEX, LION, LION_TALENTS, MANA_DRAIN, TO_HELL_AND_BACK,
};

use crate::EffectDef;
use crate::effect::{buff, debuff, fleeting, gathered};
use crate::heroes::HeroEntry;

include!(concat!(env!("OUT_DIR"), "/hero_lion.rs"));
