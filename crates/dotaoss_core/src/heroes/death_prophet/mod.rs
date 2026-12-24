//! Death Prophet (`npc_dota_hero_death_prophet`) at Dota 7.42's numbers.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/death_prophet_data.rs"));
}
pub mod formulas;
pub mod kit;
pub mod numbers;
pub mod stats;

pub use formulas::{
    exorcism_end_heal, spirit_siphon_beat_damage, witchcraft_attack_damage_pct,
    witchcraft_move_speed_bp,
};
pub use kit::{
    CRYPT_SWARM, DEATH_PROPHET, DEATH_PROPHET_TALENTS, EXORCISM, HERO_DEF, SILENCE, SPIRIT_SIPHON,
    WITCHCRAFT,
};

use crate::EffectDef;
use crate::effect::{buff, debuff, dispellable_debuff, hidden};
use crate::heroes::HeroEntry;

include!(concat!(env!("OUT_DIR"), "/hero_death_prophet.rs"));
