//! Rubick's innate Curiosity (`rubick_curiosity`, 6997): a stack per hero level, two for twenty
//! seconds for each enemy hero cast watched within `charge_radius` (Spell Steal counts its donor's
//! spell with `curiosity_steal_factor`), and one for good for each watched enemy hero that dies
//! within `grace_period` of the holder's damage. Each stack gives base damage, area of effect and
//! buff/debuff duration, all scaled by the `curiosity_factor` talent.

use dotaoss_core::heroes::rubick::data::RUBICK_CURIOSITY_V;
use dotaoss_core::{Lv, ModifierKind};
use dotaoss_proto::EffectId as Ef;

use crate::engine::Entity;
use crate::game::{AbilityBook, World};

/// What `stacks` of Curiosity give a holder with `book`: base damage, area of effect, and the
/// percent added to its buffs' and debuffs' durations.
pub fn curiosity_bonuses(stacks: u16, book: Option<&AbilityBook>) -> (i32, i32, i32) {
    let data = &RUBICK_CURIOSITY_V;
    let learned = |key: &str| book.is_some_and(|book| book.has_talent_key(key));
    // The talent's factor replaces the plain one-fold bonus (0 without it in 6997).
    let factor = data
        .curiosity_factor
        .value
        .talented_at_rank(0, learned)
        .0
        .max(1000);
    let scaled = |value: &Lv| {
        let per_stack = i64::from(value.at(0).0);
        i64::from(stacks) * per_stack * i64::from(factor) / 1_000_000
    };
    let amp_milli =
        i64::from(stacks) * i64::from(data.curiosity_modifier_amp.at(0).0) * i64::from(factor)
            / 1000;
    let clamp = |value: i64| value.clamp(0, i64::from(i32::MAX)) as i32;
    (
        clamp(scaled(&data.curiosity_attack_damage)),
        clamp(scaled(&data.curiosity_aoe_bonus)),
        clamp(amp_milli),
    )
}

impl World {
    /// The percent Curiosity adds to the durations of the buffs `source` gives.
    pub fn curiosity_buff_amp_pct(&self, source: Entity) -> i32 {
        let stacks = self.modifiers.get(source).and_then(|on_it| {
            on_it.active().find_map(|held| match held.kind {
                ModifierKind::Stacks {
                    effect: Ef::CURIOSITY,
                    stacks,
                    ..
                } => Some(stacks),
                _ => None,
            })
        });
        stacks.map_or(0, |stacks| {
            curiosity_bonuses(stacks, self.abilities.get(source)).2 / 1000
        })
    }
}
