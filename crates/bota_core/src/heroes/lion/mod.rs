//! Lion: his numbers, his body, his abilities, his talents, and the pure
//! functions of them.

pub(crate) mod data;
pub mod formulas;
pub mod kit;
pub mod numbers;

pub use formulas::{earth_spike_travel_distance, finger_of_death_damage};
pub use kit::{
    EARTH_SPIKE, FINGER_OF_DEATH, HERO_DEF, HEX, LION, LION_TALENTS, MANA_DRAIN, TO_HELL_AND_BACK,
};

use crate::EffectDef;
use crate::effect::{buff, debuff, fleeting, gathered};
use crate::heroes::HeroEntry;

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        EARTH_SPIKE,
        HEX,
        MANA_DRAIN,
        FINGER_OF_DEATH,
        TO_HELL_AND_BACK,
    ],
    effects: &[
        EffectDef {
            strong_dispellable: true,
            ..debuff(143, "modifier_lion_impale")
        },
        EffectDef {
            strong_dispellable: true,
            ..debuff(144, "modifier_lion_voodoo")
        },
        EffectDef {
            per_source: true,
            ..debuff(145, "modifier_lion_mana_drain")
        },
        buff(146, "modifier_lion_mana_drain_immunity"),
        EffectDef {
            per_source: true,
            ..debuff(147, "modifier_lion_finger_of_death")
        },
        EffectDef {
            per_source: true,
            ..debuff(148, "modifier_lion_finger_of_death_delay")
        },
        gathered(149, "modifier_lion_finger_of_death_kill_counter"),
        buff(150, "modifier_lion_finger_punch"),
        fleeting(151, "modifier_lion_to_hell_and_back_buff"),
        fleeting(152, "modifier_lion_to_hell_and_back_respawn_buff"),
    ],
    data: &data::NPC_DOTA_HERO_LION,
    ability_data: data::ABILITY_ROWS,
};
