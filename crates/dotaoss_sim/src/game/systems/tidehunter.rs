//! Tidehunter's abilities: Gush, Kraken Shell, Anchor Smash, Dead in the Water (Shard),
//! Ravage, and innate Leviathan's Catch.

use dotaoss_core::{Buff, Stat};
use dotaoss_proto::{AbilityId as Ab, EffectId as Eff};

use crate::engine::Entity;
use crate::game::World;

pub fn sb(effect: Eff, stats: &[(Stat, i32)], undispellable: bool) -> crate::game::StatBuff {
    crate::game::StatBuff {
        effect,
        buff: Buff::flat(stats),
        undispellable,
    }
}

impl World {
    pub fn tide_mod(
        &mut self,
        on: Entity,
        k: impl crate::game::AbilityModifier,
        src: Entity,
        ab: Ab,
        dur: Option<u32>,
    ) {
        self.apply_ability_stat_mod(on, k, Some(src), ab, dur);
    }
}
